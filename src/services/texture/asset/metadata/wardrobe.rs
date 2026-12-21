//! Wardrobe collection projections: owner-facing serialized metadata with
//! display names, library participation, and self-service URLs.

use std::collections::HashMap;

use crate::db::repository::{
    minecraft_texture_repo, minecraft_texture_tag_repo, texture_library_round_repo,
    wardrobe_item_repo,
};
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState};
use crate::services::texture::MinecraftWardrobeTextureMetadata;
use aster_yggdrasil_model::entities::{
    minecraft_texture_tag, texture_library_round, wardrobe_item,
};
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureLibraryStatus, MinecraftTextureType,
};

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
pub(super) async fn wardrobe_texture_metadata_with_tags<S>(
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
        name: super::texture_display_name(display_name.as_deref(), texture),
        display_name: display_name.clone(),
        hash: texture.hash.clone(),
        texture_type: texture.texture_type,
        texture_model: texture.texture_model,
        library_status,
        library_round_id,
        library_review_note,
        library_submitted_at,
        library_reviewed_at,
        tags: tags.into_iter().map(super::texture_tag_info).collect(),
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
        preview_url: (texture.texture_type == MinecraftTextureType::Skin).then(|| {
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
