//! Public-library and admin catalog projections: published listing, review
//! renders, and uploader cards.

use std::collections::{BTreeSet, HashMap};

use crate::db::repository::{
    minecraft_texture_repo, minecraft_texture_tag_repo, texture_library_round_repo,
    wardrobe_item_repo,
};
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState};
use crate::services::texture::{PublicTextureLibraryTextureMetadata, TextureImageUrlAudience};
use crate::services::user::account::AccountUser;
use crate::services::user::profile::AvatarAudience;
use aster_yggdrasil_model::entities::{
    minecraft_texture_tag, texture_library_round, wardrobe_item,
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
    S: RuntimeConfigRuntimeState + AccountRuntimeState,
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
///
/// `pub` for the texture-level re-export in `texture/mod.rs`; the private
/// module path keeps the actual reachability at `crate::services::texture`.
pub async fn latest_round_texture_library_metadata_by_texture_ids<S>(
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
    S: RuntimeConfigRuntimeState + AccountRuntimeState,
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
        name: super::texture_display_name(display_name.as_deref(), texture),
        display_name,
        hash: texture.hash.clone(),
        texture_type: texture.texture_type,
        texture_model: texture.texture_model,
        library_status,
        library_round_id,
        library_review_note,
        library_submitted_at,
        library_reviewed_at,
        tags: tags.into_iter().map(super::texture_tag_info).collect(),
        uploader: uploader.map(|user| super::texture_uploader_info(state, user, avatar_audience)),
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
