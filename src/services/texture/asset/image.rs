//! Authenticated texture image reads: the byte path behind the site-scoped
//! wardrobe-owner and admin-review image endpoints.
//!
//! Access was judged by the caller (session ownership or the admin texture
//! library capability) before these functions run, so no public serving grant
//! applies here: an owner must see a private unbound texture, a PendingReview
//! or Rejected submission, and a Withdrawn round; a reviewer must see what
//! they review.

use crate::db::repository::{
    minecraft_texture_repo, minecraft_texture_report_repo, texture_blob_repo,
    texture_library_round_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    AppConfigRuntimeState, CacheRuntimeState, DatabaseRuntimeState, MetricsRuntimeState,
    RuntimeConfigRuntimeState, TaskQueueRuntimeState, TextureStorageRuntimeState,
};
use crate::services::texture::{
    TextureBlob, TextureBlobBytes, TexturePreviewLookup, read_texture_blob_bytes,
    texture_preview_for_texture,
};

/// A texture asset (live or retained moderation evidence) together with the
/// bytes read for serving, and the object content type reported by storage.
pub struct TextureImage {
    /// The texture asset id the bytes belong to.
    pub texture_id: i64,
    /// Content hash the response ETag derives from.
    pub hash: String,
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
    Ok(TextureImage {
        texture_id: texture.id,
        hash: texture.hash,
        bytes,
    })
}

/// Reads any texture's bytes for an administrator reviewing the texture
/// library, whatever its review state. When the texture asset was hard-deleted
/// but a pending report retained its blob, the moderation evidence snapshot
/// and the retained blob still serve the image so the reviewer can see what
/// was reported.
pub async fn admin_texture_image<S>(state: &S, texture_id: i64) -> Result<TextureImage>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState + MetricsRuntimeState,
{
    if texture_id <= 0 {
        return Err(admin_texture_not_found(texture_id));
    }
    let Some(texture) = minecraft_texture_repo::find_by_id(state.reader_db(), texture_id).await?
    else {
        return admin_evidence_texture_image(state, texture_id).await;
    };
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
    Ok(TextureImage {
        texture_id: texture.id,
        hash: texture.hash,
        bytes,
    })
}

/// Serves bytes retained for a deleted texture's moderation evidence.
async fn admin_evidence_texture_image<S>(state: &S, texture_id: i64) -> Result<TextureImage>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState + MetricsRuntimeState,
{
    let evidence = match minecraft_texture_report_repo::latest_evidence_for_texture(
        state.reader_db(),
        texture_id,
    )
    .await?
    {
        Some(evidence) => evidence,
        None => {
            texture_library_round_repo::latest_evidence_for_texture(state.reader_db(), texture_id)
                .await?
                .ok_or_else(|| admin_texture_not_found(texture_id))?
        }
    };
    let blob = texture_blob_repo::find_active_by_hash(state.reader_db(), &evidence.hash)
        .await?
        .ok_or_else(|| admin_texture_not_found(texture_id))?;
    let bytes = read_texture_blob_bytes(
        state,
        &evidence.hash,
        &TextureBlob {
            storage_key: blob.storage_key,
        },
    )
    .await?;
    tracing::debug!(
        texture_id,
        hash = %evidence.hash,
        bytes = bytes.bytes.len(),
        "admin moderation evidence texture image read"
    );
    Ok(TextureImage {
        texture_id,
        hash: evidence.hash,
        bytes,
    })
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
