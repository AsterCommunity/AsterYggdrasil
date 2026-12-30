//! Shared texture-service helpers: parsing, cache invalidation, and storage guards.

use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::db::repository::minecraft_profile_repo;
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState};
use aster_forge_db::clock::WaitBound;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
};
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::services::texture::*;

pub(crate) const PNG_CONTENT_TYPE: &str = "image/png";
/// Hash URLs are content-addressed, so immutable caching is correct for the
/// content itself; its only cost is withdrawal propagation latency. One day
/// caps how long withdrawn content lingers at caches that adopt this response
/// (origin 404 → edge purge within a day), aligning the revocation horizon
/// with the forwarded-ticket exp; the daily re-fetch per edge is negligible.
/// Copies already held under a longer-lived previous response keep their
/// original TTL (RFC 9111) — edge eviction covers those.
pub(crate) const TEXTURE_CACHE_CONTROL: &str = "public, max-age=86400, immutable";
/// Cache policy for the authenticated site-scoped texture image endpoints
/// (wardrobe owner reads and admin review reads). The response body follows
/// from the caller's identity, so shared caches and CDNs must never store it;
/// the private one-day window keeps panel image grids from re-fetching every
/// navigation.
pub(crate) const TEXTURE_IMAGE_CACHE_CONTROL: &str = "private, max-age=86400";

/// Site-scoped public image URL for a texture hash (`/api/v1/texture-images/{hash}`).
///
/// Every non-protocol consumer (public library catalog, profile metadata shown
/// in the panel) points at this route, never at the launcher protocol pair
/// under `/api/yggdrasil`: the panel must not depend on protocol routes, and
/// the site route carries the same per-request serving judgment the protocol
/// route applies.
pub fn texture_site_image_url(hash: &str) -> String {
    format!("/api/v1/texture-images/{hash}")
}

/// Parses a texture type from a request path segment (`skin`/`cape`), mapping
/// unknown values to [`TextureErrorKind::InvalidTextureType`].
pub fn parse_texture_type(value: &str) -> std::result::Result<MinecraftTextureType, TextureError> {
    MinecraftTextureType::parse_path(value)
        .ok_or_else(|| TextureError::new(TextureErrorKind::InvalidTextureType))
}

/// Parses the optional skin model parameter; empty or `default` maps to the
/// classic model, `slim` to the slim model, anything else is rejected.
pub fn parse_skin_model(
    value: Option<&str>,
) -> std::result::Result<MinecraftTextureModel, TextureError> {
    match value.unwrap_or_default().trim() {
        "" | "default" => Ok(MinecraftTextureModel::Default),
        "slim" => Ok(MinecraftTextureModel::Slim),
        _ => Err(TextureError::with_detail(
            TextureErrorKind::InvalidDimensions,
            "Invalid skin model.",
        )),
    }
}

pub(crate) async fn invalidate_profile_texture_caches<S>(state: &S, profile_id: i64)
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    crate::services::yggdrasil::session_flow::invalidate_profile_properties(state, profile_id)
        .await;
    let touched: crate::errors::Result<_> = async {
        // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
        let now = state
            .clock()
            .now_unlocked(WaitBound::RowLocksOf("a Minecraft profile transaction"))?;
        minecraft_profile_repo::touch_by_id(state.writer_db(), profile_id, now).await
    }
    .await;
    if let Err(error) = touched {
        tracing::warn!(
            error = %error,
            profile_id,
            "failed to touch minecraft profile after texture cache invalidation"
        );
    }
}

/// Evicts the hash → blob lookup and this process's hash-keyed byte cache.
///
/// The lookup cache is shared (Redis in cluster deployments), so the eviction
/// is cluster-wide. It is also not load-bearing for correctness: every lookup
/// hit is validated against the database (see
/// [`texture_blob_by_hash`](crate::services::texture::texture_blob_by_hash)), so an
/// eviction that never runs (a crash between commit and invalidation, or a
/// fill racing a deletion) costs an extra read, and a lookup that starts
/// after the deletion committed never gets a stale answer. The
/// byte LRU is process-local and only consulted after a validated lookup
/// resolved the hash, so a request whose lookup starts after the deletion
/// committed cannot get the deleted texture's bytes either.
pub(crate) async fn invalidate_texture_hash_caches<S>(state: &S, hash: &str)
where
    S: CacheRuntimeState,
{
    crate::services::texture::cache::lookup::invalidate_texture_blob_lookup(state, hash).await;
    crate::services::texture::cache::bytes::delete_texture_bytes(hash);
}

/// Response payload after creating, updating, or deleting a texture-library tag.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct MinecraftTextureTagMutationResult {
    /// Final state of the affected tag.
    pub tag: MinecraftTextureTagInfo,
}

/// Result of deleting a texture from the public texture library.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct DeletedTextureLibraryTexture {
    /// Snapshot of the library texture as it looked right before deletion.
    pub texture: PublicTextureLibraryTextureMetadata,
    /// Number of profile texture bindings that referenced the deleted asset
    /// and were removed along with it.
    pub deleted_profile_binding_count: u64,
}

/// Result of taking a published library texture down administratively.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct UnpublishedTextureLibraryTexture {
    /// The texture as it exists after the takedown.
    pub texture: PublicTextureLibraryTextureMetadata,
    /// Number of profile texture bindings released with the takedown: a
    /// violating texture must not stay wearable, so admin unpublish unbinds
    /// every profile still wearing it (user self-withdrawal keeps wearing).
    pub released_profile_binding_count: u64,
}

pub(crate) fn ensure_upload_allowed(
    policy: &RuntimeYggdrasilPolicy,
    texture_type: MinecraftTextureType,
) -> std::result::Result<(), TextureError> {
    let allowed = match texture_type {
        MinecraftTextureType::Skin => policy.allow_skin_upload,
        MinecraftTextureType::Cape => policy.allow_cape_upload,
    };
    if allowed {
        Ok(())
    } else {
        Err(TextureError::new(TextureErrorKind::UploadDisabled))
    }
}

pub(in crate::services::texture) fn object_storage_key(hash: &str) -> String {
    #[expect(
        clippy::string_slice,
        reason = "hash is the 64-char hex digest this crate computes, so [..2] is inside ASCII bounds."
    )]
    let prefix = &hash[..2];
    format!("{prefix}/{hash}/{}.png", uuid::Uuid::new_v4().simple())
}

pub(in crate::services::texture) fn temporary_processed_path(source_path: &Path) -> PathBuf {
    let mut path = source_path.to_path_buf();
    path.set_extension("processed.png");
    path
}

pub(crate) fn is_valid_texture_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}
