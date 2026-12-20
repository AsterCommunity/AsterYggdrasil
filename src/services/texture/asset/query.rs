use crate::services::texture::builtin as default_skin;
use std::collections::{BTreeSet, HashMap};

use actix_web::web::Bytes;
use tokio::io::AsyncReadExt;

use crate::db::repository::{
    minecraft_profile_texture_repo, minecraft_texture_repo, minecraft_texture_tag_repo,
    texture_library_round_repo, wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    AccountRuntimeState, CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState,
    TextureStorageRuntimeState,
};
use crate::services::user::account::AccountUser;
use crate::services::user::profile::{self, AvatarAudience};
use aster_yggdrasil_model::entities::{
    minecraft_profile, minecraft_texture_tag, texture_library_round, wardrobe_item,
};
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryStatus;

/// Explicit derived state for one texture: the wardrobe membership row and
/// the library participation row (replacements for the old
/// `is_wardrobe_item`/`library_status` columns).
#[derive(Copy, Clone)]
struct TextureDerivedRefs<'a> {
    wardrobe: Option<&'a wardrobe_item::Model>,
    library_entry: Option<&'a texture_library_round::Model>,
}

use crate::services::texture::{
    MinecraftTextureMetadata, MinecraftTextureMetadataSource, MinecraftTextureTagInfo,
    MinecraftTextureUploaderInfo, MinecraftWardrobeTextureMetadata,
    PublicTextureLibraryTextureMetadata, TextureBlob, TextureBlobBytes, TextureImageUrlAudience,
    is_valid_texture_hash,
};

/// Looks up a wardrobe texture asset by its SHA-256 hash; `None` for invalid
/// hashes or unknown content.
pub async fn texture_by_hash<S: DatabaseRuntimeState>(
    state: &S,
    hash: &str,
) -> Result<Option<minecraft_texture_repo::TextureAsset>> {
    if !is_valid_texture_hash(hash) {
        tracing::debug!(hash, "texture lookup skipped invalid hash");
        return Ok(None);
    }
    let texture = minecraft_texture_repo::find_by_hash(state.reader_db(), hash).await?;
    tracing::debug!(hash, found = texture.is_some(), "looked up texture by hash");
    Ok(texture)
}

/// Resolves a hash to the object-storage key of its texture blob through the
/// hash lookup cache. Invalid hashes yield `None`.
///
/// The cache is a hint and the database is the truth (the AsterDrive
/// share-token cache pattern): a hit is confirmed with one indexed statement
/// that the hash still resolves to the cached generation's storage key. A
/// mismatch (the asset was deleted, or the hash now resolves to another
/// generation) drops the entry and falls through to a fresh lookup. A missed
/// or racing invalidation therefore costs one extra read: a lookup that
/// starts after a deletion (or generation change) committed never resolves
/// to the retired generation, on this node or any other node sharing the
/// cache. A lookup already validated before the commit may still finish with
/// the key it saw; that in-flight window is accepted, not locked away. Fills
/// need no conditional write for the same reason: a fill racing a deletion
/// is caught by the next hit's validation.
pub async fn texture_blob_by_hash<S>(state: &S, hash: &str) -> Result<Option<TextureBlob>>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    if !is_valid_texture_hash(hash) {
        tracing::debug!(hash, "texture blob lookup skipped invalid hash");
        return Ok(None);
    }
    if let Some(cached) =
        crate::services::texture::cache::lookup::get_texture_blob_lookup(state, hash).await
    {
        if minecraft_texture_repo::hash_resolves_to_storage_key(
            state.reader_db(),
            hash,
            &cached.storage_key,
        )
        .await?
        {
            tracing::debug!(hash, "texture blob lookup cache hit");
            return Ok(Some(cached));
        }
        tracing::debug!(
            hash,
            cached_storage_key = %cached.storage_key,
            "texture blob lookup cache entry is stale; refreshing"
        );
        crate::services::texture::cache::lookup::invalidate_texture_blob_lookup(state, hash).await;
    }
    let blob = minecraft_texture_repo::find_by_hash(state.reader_db(), hash)
        .await?
        .map(|texture| TextureBlob {
            storage_key: texture.storage_key,
        });
    if let Some(filled) = blob.as_ref() {
        crate::services::texture::cache::lookup::set_texture_blob_lookup(state, hash, filled).await;
    }
    tracing::debug!(
        hash,
        found = blob.is_some(),
        "looked up texture blob by hash"
    );
    Ok(blob)
}

/// Whether `hash` may be served through the public, unauthenticated Yggdrasil
/// texture routes (`/textures/{hash}` and the previews rendered from it).
///
/// The byte layer judges **consumption semantics**, not raw visibility; at
/// least one grant must hold:
///
/// - an active profile binding references the hash (protocol consumption:
///   protocol uploads default to `Private` and launchers constantly load
///   Private-bound skins), or
/// - the texture's library round is `Published`.
///
/// Owner-facing paths (wardrobe, admin review) keep their own scoping and do
/// not go through this judgment.
///
/// Judged **per request, before any cache is consulted** — including byte-LRU
/// hits — following the `texture_blob_by_hash` rule that the cache is a hint
/// for content lookup while the database is the truth for serving permission.
/// Invalidation-on-write was rejected: the grant's inputs span profile
/// binds/unbinds, review decisions, withdrawals, and visibility switches
/// across many write paths, so a missed hook would silently resurrect
/// revoked content, while the per-request cost is one indexed existence
/// statement on the bound hot path (the common launcher case) and two on the
/// published-only path.
///
/// The content lookup and this grant check are two independent statements, so
/// a takedown committing between them answers an in-flight request with 404
/// even though it was authorized when it started. That window is accepted on
/// purpose: revocation must fail closed, and folding both reads into one
/// statement would narrow — not close — the window (a takedown between the
/// statement and the byte serve remains) while making the hot-path query
/// heavier.
async fn texture_serving_granted<C: sea_orm::ConnectionTrait>(db: &C, hash: &str) -> Result<bool> {
    if minecraft_profile_texture_repo::hash_has_active_binding(db, hash).await? {
        return Ok(true);
    }
    texture_library_round_repo::hash_has_published_round(db, hash).await
}

/// [`texture_blob_by_hash`] gated by the public serving judgment: `None` when
/// no active generation holds the hash or when no consumption grant applies
/// (the caller answers 404 without cacheable headers).
pub async fn serving_texture_blob_by_hash<S>(state: &S, hash: &str) -> Result<Option<TextureBlob>>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    let Some(blob) = texture_blob_by_hash(state, hash).await? else {
        return Ok(None);
    };
    if !texture_serving_granted(state.reader_db(), hash).await? {
        tracing::debug!(hash, "texture serving judgment rejected the hash");
        return Ok(None);
    }
    Ok(Some(blob))
}

/// [`texture_by_hash`] gated by the public serving judgment, for callers that
/// need the full asset (preview resolution needs the texture type and model);
/// `None` under the same conditions as
/// [`serving_texture_blob_by_hash`].
pub async fn serving_texture_by_hash<S: DatabaseRuntimeState>(
    state: &S,
    hash: &str,
) -> Result<Option<minecraft_texture_repo::TextureAsset>> {
    let Some(texture) = texture_by_hash(state, hash).await? else {
        return Ok(None);
    };
    if !texture_serving_granted(state.reader_db(), &texture.hash).await? {
        tracing::debug!(hash, "texture serving judgment rejected the hash");
        return Ok(None);
    }
    Ok(Some(texture))
}

/// Reads a texture blob's bytes for serving, through the in-process LRU.
///
/// Hits return the resident copy without touching object storage; misses read
/// the object once (metadata for the content type, then the stream), populate
/// the cache, and return the bytes.
///
/// The `texture` key may come from the hash lookup cache, which can hold a
/// generation that was retired after the lookup filled it (a fill racing a
/// deletion). Generation keys are immutable, so a missing object is detected
/// structurally: the stale lookup entry is evicted, the hash is resolved again
/// from the database, and a newer generation is read once.
pub async fn read_texture_blob_bytes<S>(
    state: &S,
    hash: &str,
    texture: &TextureBlob,
) -> Result<TextureBlobBytes>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    if let Some(cached) = crate::services::texture::cache::bytes::get_texture_bytes(hash) {
        tracing::debug!(hash, "texture blob bytes cache hit");
        return Ok(TextureBlobBytes {
            bytes: cached.bytes,
            content_type: cached.content_type,
        });
    }

    let (bytes, content_type) = match read_texture_object(state, &texture.storage_key).await {
        Ok(object) => object,
        Err(aster_yggdrasil_texture_storage::TextureStoreError::NotFound { context }) => {
            tracing::debug!(
                hash,
                storage_key = %texture.storage_key,
                context,
                "texture blob object missing; repairing hash lookup"
            );
            crate::services::texture::cache::lookup::invalidate_texture_blob_lookup(state, hash)
                .await;
            let Some(current) = minecraft_texture_repo::find_by_hash(state.writer_db(), hash)
                .await?
                .filter(|current| current.storage_key != texture.storage_key)
            else {
                return Err(AsterError::record_not_found(format!(
                    "texture blob object for hash {hash}"
                )));
            };
            let object = read_texture_object(state, &current.storage_key).await?;
            crate::services::texture::cache::lookup::set_texture_blob_lookup(
                state,
                hash,
                &TextureBlob {
                    storage_key: current.storage_key,
                },
            )
            .await;
            object
        }
        Err(error) => return Err(error.into()),
    };
    let payload = Bytes::from(bytes);
    crate::services::texture::cache::bytes::store_texture_bytes(
        hash,
        payload.clone(),
        content_type,
    );
    Ok(TextureBlobBytes {
        bytes: payload,
        content_type: content_type.to_owned(),
    })
}

async fn read_texture_object<S>(
    state: &S,
    storage_key: &str,
) -> std::result::Result<(Vec<u8>, &'static str), aster_yggdrasil_texture_storage::TextureStoreError>
where
    S: TextureStorageRuntimeState,
{
    let metadata = state.texture_storage().metadata(storage_key).await?;
    let mut stream = state.texture_storage().get_stream(storage_key).await?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.map_err(|error| {
        aster_yggdrasil_texture_storage::TextureStoreError::backend(format!(
            "read texture blob object: {error}"
        ))
    })?;
    tracing::debug!(
        storage_key,
        size = bytes.len(),
        "read texture blob from object storage"
    );
    Ok((bytes, metadata.content_type))
}

/// Lists every texture binding on the profile, one entry per occupied slot.
pub async fn textures_for_profile<S: DatabaseRuntimeState>(
    state: &S,
    profile_id: i64,
) -> Result<Vec<minecraft_profile_texture_repo::ProfileTexture>> {
    let textures =
        minecraft_profile_texture_repo::list_by_profile(state.reader_db(), profile_id).await?;
    tracing::debug!(
        profile_id,
        count = textures.len(),
        "listed textures for profile"
    );
    Ok(textures)
}

/// Builds serialized metadata for every texture bound to the profile,
/// appending the UUID-derived default skin entry when the skin slot is empty
/// so clients always see a wearable skin.
pub async fn texture_metadata_for_profile<S>(
    state: &S,
    profile: &minecraft_profile::Model,
) -> Result<Vec<MinecraftTextureMetadata>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    let textures =
        minecraft_profile_texture_repo::list_by_profile(state.reader_db(), profile.id).await?;
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        count = textures.len(),
        "building texture metadata for profile"
    );
    let texture_ids = textures
        .iter()
        .map(|texture| texture.texture.id)
        .collect::<Vec<_>>();
    let wardrobe_by_texture =
        wardrobe_item_repo::list_for_texture_ids(state.reader_db(), &texture_ids).await?;
    let mut metadata = textures
        .iter()
        .map(|texture| {
            let display_name = wardrobe_by_texture
                .get(&texture.texture.id)
                .and_then(|item| item.display_name.clone());
            texture_metadata(state, profile, texture, display_name.as_deref())
        })
        .collect::<Vec<_>>();
    if !metadata.iter().any(|texture| {
        texture.texture_type == aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType::Skin
    }) {
        metadata.push(default_skin_metadata(state, profile)?);
    }
    Ok(metadata)
}

/// Maps one profile texture binding into [`MinecraftTextureMetadata`],
/// deriving the texture and preview URLs from the runtime Yggdrasil policy.
/// Pure projection; no database access.
pub fn texture_metadata<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture: &minecraft_profile_texture_repo::ProfileTexture,
    display_name: Option<&str>,
) -> MinecraftTextureMetadata
where
    S: RuntimeConfigRuntimeState,
{
    MinecraftTextureMetadata {
        id: texture.binding.id,
        texture_id: texture.texture.id,
        name: texture_display_name(display_name, &texture.texture),
        display_name: display_name.map(str::to_string),
        profile_id: profile.id,
        profile_uuid: profile.uuid.clone(),
        profile_name: profile.name.clone(),
        hash: texture.texture.hash.clone(),
        texture_type: texture.binding.texture_type,
        texture_model: texture.texture.texture_model,
        width: texture.texture.width,
        height: texture.texture.height,
        file_size: texture.texture.file_size,
        mime_type: texture.texture.mime_type.clone(),
        // Site-scoped public image route: the panel renders this DTO and must
        // never load the launcher protocol pair under `/api/yggdrasil`.
        url: crate::services::texture::texture_site_image_url(&texture.texture.hash),
        preview_url: crate::services::texture::current_texture_preview_url(
            state.runtime_config(),
            &texture.texture.hash,
            texture.binding.texture_type,
            texture.texture.texture_model,
        ),
        source: MinecraftTextureMetadataSource::Bound,
        created_at: texture.binding.created_at,
        updated_at: texture.binding.updated_at,
    }
}

/// Builds [`MinecraftTextureMetadata`] for the built-in default skin chosen
/// from the profile UUID; used as the stand-in entry when no skin is bound.
pub fn default_skin_metadata<S>(
    state: &S,
    profile: &minecraft_profile::Model,
) -> Result<MinecraftTextureMetadata>
where
    S: RuntimeConfigRuntimeState,
{
    let skin = default_skin::for_profile_uuid(&profile.uuid);
    Ok(MinecraftTextureMetadata {
        id: 0,
        texture_id: 0,
        name: "Default skin".to_string(),
        display_name: None,
        profile_id: profile.id,
        profile_uuid: profile.uuid.clone(),
        profile_name: profile.name.clone(),
        hash: skin.hash.to_string(),
        texture_type: aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType::Skin,
        texture_model: skin.model,
        width: skin.width,
        height: skin.height,
        file_size: skin.file_size,
        mime_type: "image/png".to_string(),
        // Same site-scoped public image route as bound textures; the route
        // serves the embedded default skins by hash, so the panel's stand-in
        // entry keeps rendering without touching a protocol route.
        url: crate::services::texture::texture_site_image_url(skin.hash),
        preview_url: crate::services::texture::current_texture_preview_url(
            state.runtime_config(),
            skin.hash,
            aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType::Skin,
            skin.model,
        ),
        source: MinecraftTextureMetadataSource::Default,
        created_at: profile.created_at,
        updated_at: profile.updated_at,
    })
}

/// Batch-fetched derived rows for a set of textures: the explicit wardrobe
/// membership and library entry rows that replaced the old
/// `is_wardrobe_item`/`library_status` columns.
struct DerivedTextureRows {
    wardrobe_by_texture: HashMap<i64, wardrobe_item::Model>,
    entry_by_texture: HashMap<i64, texture_library_round::Model>,
}

async fn fetch_derived_rows<S: DatabaseRuntimeState>(
    state: &S,
    texture_ids: &[i64],
) -> Result<DerivedTextureRows> {
    Ok(DerivedTextureRows {
        wardrobe_by_texture: wardrobe_item_repo::list_for_texture_ids(
            state.reader_db(),
            texture_ids,
        )
        .await?,
        entry_by_texture: texture_library_round_repo::list_latest_for_texture_ids(
            state.reader_db(),
            texture_ids,
        )
        .await?,
    })
}

/// Maps a wardrobe texture asset into [`MinecraftWardrobeTextureMetadata`]
/// with no library tags attached.
pub async fn wardrobe_texture_metadata<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    wardrobe_texture_metadata_with_tags(state, texture, Vec::new()).await
}

/// Same as [`wardrobe_texture_metadata`], with the texture's library tags
/// rendered into the output.
pub async fn wardrobe_texture_metadata_with_tags<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
    tags: Vec<minecraft_texture_tag::Model>,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    wardrobe_texture_metadata_with_tags_on(state.reader_db(), texture, tags).await
}

/// Same as `wardrobe_texture_metadata_with_tags`, but the derived rows
/// (wardrobe entry, library entry) are read from the given connection, so a
/// caller can project inside its own transaction.
pub async fn wardrobe_texture_metadata_with_tags_on<C>(
    db: &C,
    texture: &minecraft_texture_repo::TextureAsset,
    tags: Vec<minecraft_texture_tag::Model>,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    C: sea_orm::ConnectionTrait,
{
    let wardrobe = wardrobe_item_repo::find_by_texture(db, texture.id).await?;
    let entry = texture_library_round_repo::find_latest_by_texture(db, texture.id).await?;
    Ok(wardrobe_texture_metadata_from_parts(
        texture,
        wardrobe.as_ref(),
        entry.as_ref(),
        tags,
    ))
}

/// Wardrobe metadata assembled entirely from caller-provided rows, for
/// responses that follow a write: every row was carried out of the write
/// transaction, so no post-commit query can turn the committed write into an
/// error or a view of a later concurrent change.
pub async fn wardrobe_texture_metadata_from_rows(
    texture: &minecraft_texture_repo::TextureAsset,
    wardrobe: Option<&wardrobe_item::Model>,
    library_entry: Option<&texture_library_round::Model>,
    tags: Vec<minecraft_texture_tag::Model>,
) -> Result<MinecraftWardrobeTextureMetadata> {
    Ok(wardrobe_texture_metadata_from_parts(
        texture,
        wardrobe,
        library_entry,
        tags,
    ))
}

/// Shared projection for [`MinecraftWardrobeTextureMetadata`]. `wardrobe` is
/// the explicit collection row (absent means the texture is not in a
/// wardrobe); `entry` is the library participation row (absent means never
/// submitted, `Withdrawn` records a prior departure).
fn wardrobe_texture_metadata_from_parts(
    texture: &minecraft_texture_repo::TextureAsset,
    wardrobe: Option<&wardrobe_item::Model>,
    entry: Option<&texture_library_round::Model>,
    tags: Vec<minecraft_texture_tag::Model>,
) -> MinecraftWardrobeTextureMetadata {
    let library_status = match entry {
        Some(entry) => match entry.status {
            aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus::PendingReview => {
                MinecraftTextureLibraryStatus::PendingReview
            }
            aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus::Published => {
                MinecraftTextureLibraryStatus::Published
            }
            aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus::Rejected => {
                MinecraftTextureLibraryStatus::Rejected
            }
            aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus::Withdrawn => {
                MinecraftTextureLibraryStatus::Private
            }
        },
        None => MinecraftTextureLibraryStatus::Private,
    };
    let (library_round_id, library_submitted_at, library_reviewed_at, library_review_note) = entry
        .map(|entry| {
            (
                Some(entry.id),
                entry.submitted_at,
                entry.reviewed_at,
                entry.review_note.clone(),
            )
        })
        .unwrap_or((None, None, None, None));
    let display_name = wardrobe.and_then(|item| item.display_name.clone());
    MinecraftWardrobeTextureMetadata {
        id: texture.id,
        name: texture_display_name(display_name.as_deref(), texture),
        display_name: display_name.clone(),
        hash: texture.hash.clone(),
        texture_type: texture.texture_type,
        texture_model: texture.texture_model,
        library_status,
        library_round_id,
        library_review_note,
        library_submitted_at,
        library_reviewed_at,
        tags: tags.into_iter().map(texture_tag_info).collect(),
        width: texture.width,
        height: texture.height,
        file_size: texture.file_size,
        mime_type: texture.mime_type.clone(),
        // The panel reads its own textures through the authenticated
        // site-scoped image endpoints (judged by ownership), never through
        // the launcher protocol byte routes: a private unbound texture, a
        // PendingReview or Rejected submission, and a Withdrawn round must
        // all render for the owner.
        url: format!("/api/v1/me/wardrobe/textures/{}/image", texture.id),
        // The model query parameter is cache variation, not selection: the
        // endpoint renders by the row's current model, and the parameter
        // only gives a model switch a fresh request address so a private
        // cache never keeps serving the previous posture (the avatar URLs'
        // `?v=` role).
        preview_url: (texture.texture_type
            == aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType::Skin)
            .then(|| {
                format!(
                    "/api/v1/me/wardrobe/textures/{}/preview?model={}",
                    texture.id,
                    texture.texture_model.as_str()
                )
            }),
        created_at: texture.created_at,
        updated_at: texture.updated_at,
    }
}

fn texture_display_name(
    display_name: Option<&str>,
    texture: &minecraft_texture_repo::TextureAsset,
) -> String {
    display_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| texture.hash.chars().take(16).collect())
}

/// Batch variant of `wardrobe_texture_metadata_with_tags`: fetches tags,
/// wardrobe entries, and library entries for all given textures in batched
/// queries before projecting each one.
pub async fn wardrobe_texture_metadata_by_texture_ids<S>(
    state: &S,
    textures: &[minecraft_texture_repo::TextureAsset],
) -> Result<Vec<MinecraftWardrobeTextureMetadata>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    let texture_ids = textures
        .iter()
        .map(|texture| texture.id)
        .collect::<Vec<_>>();
    let mut tags_by_texture =
        minecraft_texture_tag_repo::list_for_texture_ids(state.reader_db(), &texture_ids).await?;
    let derived = fetch_derived_rows(state, &texture_ids).await?;
    Ok(textures
        .iter()
        .map(|texture| {
            let wardrobe = derived.wardrobe_by_texture.get(&texture.id);
            let entry = derived.entry_by_texture.get(&texture.id);
            wardrobe_texture_metadata_from_parts(
                texture,
                wardrobe,
                entry,
                tags_by_texture.remove(&texture.id).unwrap_or_default(),
            )
        })
        .collect())
}

/// Builds the public catalog projection for textures selected as published.
///
/// Pass the connection that ran the selection (the catalog uses one read
/// snapshot), so the published round, wardrobe display name, and uploader rows
/// are those that passed the filter. The published round of every texture is
/// read again and rendered exactly; a texture without one is dropped, so the
/// catalog never returns an entry as private or with another round's review
/// state.
pub async fn public_texture_library_metadata_for_published<S, C>(
    state: &S,
    db: &C,
    textures: &[minecraft_texture_repo::TextureAsset],
) -> Result<Vec<PublicTextureLibraryTextureMetadata>>
where
    S: RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
    C: sea_orm::ConnectionTrait,
{
    let texture_ids = textures
        .iter()
        .map(|texture| texture.id)
        .collect::<Vec<_>>();
    let published =
        texture_library_round_repo::list_published_for_texture_ids(db, &texture_ids).await?;
    let textures = textures
        .iter()
        .filter(|texture| published.contains_key(&texture.id))
        .cloned()
        .collect::<Vec<_>>();
    texture_library_metadata_by_texture_ids(
        state,
        db,
        &textures,
        published,
        None,
        TextureImageUrlAudience::PublicLibrary,
    )
    .await
}

/// Batch admin projection rendering each texture's latest round; uploader
/// avatars point at the admin avatar API path instead of the self-service one.
pub async fn admin_texture_library_metadata_by_texture_ids<S>(
    state: &S,
    textures: &[minecraft_texture_repo::TextureAsset],
) -> Result<Vec<PublicTextureLibraryTextureMetadata>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    latest_round_texture_library_metadata_by_texture_ids(
        state,
        textures,
        Some(AvatarAudience::AdminUser),
        TextureImageUrlAudience::Admin,
    )
    .await
}

/// Batch projection of each texture's latest round without any published
/// filter — the shape report snapshots need, since a report outlives the
/// publication it targeted. `url_audience` decides whose URL pair the
/// snapshots carry; the public reporter sees self-service avatars, the
/// admin report view sees the admin ones.
pub(in crate::services::texture) async fn latest_round_texture_library_metadata_by_texture_ids<S>(
    state: &S,
    textures: &[minecraft_texture_repo::TextureAsset],
    avatar_audience: Option<AvatarAudience>,
    url_audience: TextureImageUrlAudience,
) -> Result<Vec<PublicTextureLibraryTextureMetadata>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    let texture_ids = textures
        .iter()
        .map(|texture| texture.id)
        .collect::<Vec<_>>();
    let latest =
        texture_library_round_repo::list_latest_for_texture_ids(state.reader_db(), &texture_ids)
            .await?;
    texture_library_metadata_by_texture_ids(
        state,
        state.reader_db(),
        textures,
        latest,
        avatar_audience,
        url_audience,
    )
    .await
}

async fn texture_library_metadata_by_texture_ids<S, C>(
    state: &S,
    db: &C,
    textures: &[minecraft_texture_repo::TextureAsset],
    entries_by_texture: HashMap<i64, texture_library_round::Model>,
    avatar_audience: Option<AvatarAudience>,
    url_audience: TextureImageUrlAudience,
) -> Result<Vec<PublicTextureLibraryTextureMetadata>>
where
    S: RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
    C: sea_orm::ConnectionTrait,
{
    let texture_ids = textures
        .iter()
        .map(|texture| texture.id)
        .collect::<Vec<_>>();
    let user_ids = textures
        .iter()
        .map(|texture| texture.user_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut tags_by_texture =
        minecraft_texture_tag_repo::list_for_texture_ids(db, &texture_ids).await?;
    let wardrobe_by_texture = wardrobe_item_repo::list_for_texture_ids(db, &texture_ids).await?;
    let users_by_id = AccountUser::find_many(db, state.accounts().accounts(), &user_ids).await?;

    Ok(textures
        .iter()
        .map(|texture| {
            public_texture_library_metadata_with_tags(
                state,
                texture,
                TextureDerivedRefs {
                    wardrobe: wardrobe_by_texture.get(&texture.id),
                    library_entry: entries_by_texture.get(&texture.id),
                },
                tags_by_texture.remove(&texture.id).unwrap_or_default(),
                users_by_id.get(&texture.user_id),
                avatar_audience,
                url_audience,
            )
        })
        .collect())
}

/// Admin projection of one texture rendering its latest round; uploader
/// avatars point at the admin avatar API path (`/admin/avatars/...`).
pub async fn admin_texture_library_metadata<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    texture_library_metadata_on(
        state,
        state.writer_db(),
        texture,
        Some(AvatarAudience::AdminUser),
        TextureImageUrlAudience::Admin,
    )
    .await
}

/// Admin projection assembled entirely from rows carried out of the review
/// transaction (asset, wardrobe entry, library entry, tags, uploader,
/// uploader profile): a failed post-commit query can no longer turn a
/// committed review decision into an error, and a concurrent withdrawal
/// cannot flip the response to another state.
pub async fn admin_texture_library_metadata_from_rows<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
    wardrobe: Option<&wardrobe_item::Model>,
    review_entry: &texture_library_round::Model,
    review_tags: Vec<minecraft_texture_tag::Model>,
    uploader: &AccountUser,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: RuntimeConfigRuntimeState,
{
    Ok(public_texture_library_metadata_with_tags(
        state,
        texture,
        TextureDerivedRefs {
            wardrobe,
            library_entry: Some(review_entry),
        },
        review_tags,
        Some(uploader),
        Some(AvatarAudience::AdminUser),
        TextureImageUrlAudience::Admin,
    ))
}

async fn texture_library_metadata_on<S, C>(
    state: &S,
    db: &C,
    texture: &minecraft_texture_repo::TextureAsset,
    avatar_audience: Option<AvatarAudience>,
    url_audience: TextureImageUrlAudience,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
    C: sea_orm::ConnectionTrait,
{
    let tags = minecraft_texture_tag_repo::list_for_texture(db, texture.id).await?;
    let wardrobe = wardrobe_item_repo::find_by_texture(db, texture.id).await?;
    let entry = texture_library_round_repo::find_latest_by_texture(db, texture.id).await?;
    let uploader = AccountUser::find(
        db,
        state.accounts().accounts(),
        aster_forge_auth::AccountId::new(texture.user_id),
    )
    .await?;
    Ok(public_texture_library_metadata_with_tags(
        state,
        texture,
        TextureDerivedRefs {
            wardrobe: wardrobe.as_ref(),
            library_entry: entry.as_ref(),
        },
        tags,
        uploader.as_ref(),
        avatar_audience,
        url_audience,
    ))
}

fn public_texture_library_metadata_with_tags<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
    derived: TextureDerivedRefs<'_>,
    tags: Vec<minecraft_texture_tag::Model>,
    uploader: Option<&AccountUser>,
    avatar_audience: Option<AvatarAudience>,
    url_audience: TextureImageUrlAudience,
) -> PublicTextureLibraryTextureMetadata
where
    S: RuntimeConfigRuntimeState,
{
    use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus;
    let wardrobe = derived.wardrobe;
    let entry = derived.library_entry;
    let library_status = match entry {
        Some(entry) => match entry.status {
            MinecraftTextureLibraryRoundStatus::PendingReview => {
                MinecraftTextureLibraryStatus::PendingReview
            }
            MinecraftTextureLibraryRoundStatus::Published => {
                MinecraftTextureLibraryStatus::Published
            }
            MinecraftTextureLibraryRoundStatus::Rejected => MinecraftTextureLibraryStatus::Rejected,
            MinecraftTextureLibraryRoundStatus::Withdrawn => MinecraftTextureLibraryStatus::Private,
        },
        None => MinecraftTextureLibraryStatus::Private,
    };
    let (library_round_id, library_submitted_at, library_reviewed_at, library_review_note) = entry
        .map(|entry| {
            (
                Some(entry.id),
                entry.submitted_at,
                entry.reviewed_at,
                entry.review_note.clone(),
            )
        })
        .unwrap_or((None, None, None, None));
    // The publicly shown display name is the uploader's wardrobe label for
    // this texture (the explicit replacement for the old row-level column).
    let display_name = wardrobe.and_then(|item| item.display_name.clone());
    // The public library and the profile views are panel surfaces: both carry
    // site-scoped URLs and never the launcher protocol pair. The admin panel
    // must render textures in every review state, so it carries the
    // site-scoped authenticated pair judged by the admin capability.
    let skin =
        texture.texture_type == aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType::Skin;
    let (url, preview_url) = match url_audience {
        // The public library is rendered by the panel, which must never load
        // the launcher protocol pair under `/api/yggdrasil`; library cards
        // point at the site-scoped public image route instead (the same
        // per-request serving judgment the protocol route applies).
        TextureImageUrlAudience::PublicLibrary => (
            crate::services::texture::texture_site_image_url(&texture.hash),
            crate::services::texture::current_texture_preview_url(
                state.runtime_config(),
                &texture.hash,
                texture.texture_type,
                texture.texture_model,
            ),
        ),
        TextureImageUrlAudience::Admin => (
            format!("/api/v1/admin/textures/{}/image", texture.id),
            skin.then(|| {
                format!(
                    "/api/v1/admin/textures/{}/preview?model={}",
                    texture.id,
                    texture.texture_model.as_str()
                )
            }),
        ),
    };
    PublicTextureLibraryTextureMetadata {
        id: texture.id,
        name: texture_display_name(display_name.as_deref(), texture),
        display_name,
        hash: texture.hash.clone(),
        texture_type: texture.texture_type,
        texture_model: texture.texture_model,
        library_status,
        library_round_id,
        library_review_note,
        library_submitted_at,
        library_reviewed_at,
        tags: tags.into_iter().map(texture_tag_info).collect(),
        uploader: uploader.map(|user| texture_uploader_info(state, user, avatar_audience)),
        width: texture.width,
        height: texture.height,
        file_size: texture.file_size,
        mime_type: texture.mime_type.clone(),
        url,
        preview_url,
        created_at: texture.created_at,
        updated_at: texture.updated_at,
    }
}

fn texture_uploader_info<S>(
    state: &S,
    user: &AccountUser,
    avatar_audience: Option<AvatarAudience>,
) -> MinecraftTextureUploaderInfo
where
    S: RuntimeConfigRuntimeState,
{
    let name = user
        .profile()
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(user.username())
        .to_owned();
    let avatar = avatar_audience
        .map(|avatar_audience| {
            profile::build_profile_info(
                user,
                avatar_audience,
                &profile::resolve_gravatar_base_url(state),
            )
            .avatar
        })
        .unwrap_or_else(|| profile::AvatarInfo {
            source: aster_yggdrasil_model::types::user::AvatarSource::None,
            url_512: None,
            url_1024: None,
            version: 0,
        });
    MinecraftTextureUploaderInfo {
        id: user.id(),
        username: user.username().to_owned(),
        public_uuid: user.account().public_id().get().simple().to_string(),
        name,
        avatar,
    }
}

/// Maps a tag row into its serialized [`MinecraftTextureTagInfo`] form.
pub fn texture_tag_info(tag: minecraft_texture_tag::Model) -> MinecraftTextureTagInfo {
    MinecraftTextureTagInfo {
        id: tag.id,
        name: tag.name,
        color: tag.color,
        sort_order: tag.sort_order,
        created_at: tag.created_at,
        updated_at: tag.updated_at,
    }
}
