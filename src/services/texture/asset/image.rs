//! Authenticated texture image reads: the byte path behind the site-scoped
//! wardrobe-owner and admin-review image endpoints.
//!
//! Access was judged by the caller (session ownership or the admin texture
//! library capability) before these functions run, so no public serving grant
//! applies here: an owner must see a private unbound texture, a PendingReview
//! or Rejected submission, and a Withdrawn round; a reviewer must see what
//! they review.

use crate::db::repository::minecraft_texture_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{
    AppConfigRuntimeState, CacheRuntimeState, DatabaseRuntimeState, MetricsRuntimeState,
    RuntimeConfigRuntimeState, TaskQueueRuntimeState, TextureStorageRuntimeState,
};
use crate::services::texture::{
    TextureBlob, TextureBlobBytes, TexturePreviewLookup, read_texture_blob_bytes,
    texture_preview_for_texture,
};

/// A texture asset together with the bytes read for serving, and the object
/// content type reported by storage.
pub struct TextureImage {
    /// The asset row the bytes belong to (the ETag derives from its hash).
    pub texture: minecraft_texture_repo::TextureAsset,
    /// PNG payload and object-storage content type.
    pub bytes: TextureBlobBytes,
}

/// Reads a wardrobe texture's bytes for its owner, whatever its visibility or
/// library state.
pub async fn wardrobe_texture_image<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<TextureImage>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState + MetricsRuntimeState,
{
    let texture = wardrobe_owned_texture(state, user_id, texture_id).await?;
    let bytes = read_texture_blob_bytes(
        state,
        &texture.hash,
        &TextureBlob {
            storage_key: texture.storage_key.clone(),
        },
    )
    .await?;
    tracing::debug!(
        user_id,
        texture_id = texture.id,
        bytes = bytes.bytes.len(),
        "wardrobe texture image read"
    );
    Ok(TextureImage { texture, bytes })
}

/// Reads any texture's bytes for an administrator reviewing the texture
/// library, whatever its review state.
pub async fn admin_texture_image<S>(state: &S, texture_id: i64) -> Result<TextureImage>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState + MetricsRuntimeState,
{
    if texture_id <= 0 {
        return Err(admin_texture_not_found(texture_id));
    }
    let texture = minecraft_texture_repo::find_by_id(state.reader_db(), texture_id)
        .await?
        .ok_or_else(|| admin_texture_not_found(texture_id))?;
    let bytes = read_texture_blob_bytes(
        state,
        &texture.hash,
        &TextureBlob {
            storage_key: texture.storage_key.clone(),
        },
    )
    .await?;
    tracing::debug!(
        texture_id = texture.id,
        bytes = bytes.bytes.len(),
        "admin texture image read"
    );
    Ok(TextureImage { texture, bytes })
}

fn wardrobe_texture_not_found(texture_id: i64) -> AsterError {
    AsterError::record_not_found_code(
        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
        format!("wardrobe texture '{texture_id}'"),
    )
}

fn admin_texture_not_found(texture_id: i64) -> AsterError {
    AsterError::record_not_found_code(
        crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
        format!("texture library texture '{texture_id}'"),
    )
}

/// Resolves the wardrobe-owner preview lookup for one owned texture: the
/// shared preview pipeline without the public serving grant. Skins answer
/// from cache or object storage and enqueue a render task on a miss; other
/// texture types have no preview. The response validator comes from the
/// lookup's own storage key.
pub async fn wardrobe_texture_preview<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<TexturePreviewLookup>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + AppConfigRuntimeState
        + TaskQueueRuntimeState
        + MetricsRuntimeState,
{
    let texture = wardrobe_owned_texture(state, user_id, texture_id).await?;
    let lookup = texture_preview_for_texture(state, &texture).await?;
    tracing::debug!(user_id, texture_id, "wardrobe texture preview resolved");
    Ok(lookup)
}

/// Resolves the admin review preview lookup for one texture, whatever its
/// review state. The response validator comes from the lookup's own storage
/// key.
pub async fn admin_texture_preview<S>(state: &S, texture_id: i64) -> Result<TexturePreviewLookup>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + AppConfigRuntimeState
        + TaskQueueRuntimeState
        + MetricsRuntimeState,
{
    if texture_id <= 0 {
        return Err(admin_texture_not_found(texture_id));
    }
    let texture = minecraft_texture_repo::find_by_id(state.reader_db(), texture_id)
        .await?
        .ok_or_else(|| admin_texture_not_found(texture_id))?;
    let lookup = texture_preview_for_texture(state, &texture).await?;
    tracing::debug!(texture_id, "admin texture preview resolved");
    Ok(lookup)
}

/// Loads one texture asset owned by `user_id`, with the wardrobe endpoint's
/// not-found semantics.
async fn wardrobe_owned_texture<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<minecraft_texture_repo::TextureAsset>
where
    S: DatabaseRuntimeState,
{
    if texture_id <= 0 {
        return Err(wardrobe_texture_not_found(texture_id));
    }
    minecraft_texture_repo::find_by_id_for_user(state.reader_db(), texture_id, user_id)
        .await?
        .ok_or_else(|| wardrobe_texture_not_found(texture_id))
}
