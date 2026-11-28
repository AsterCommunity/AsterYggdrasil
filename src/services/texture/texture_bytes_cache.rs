//! In-process LRU for raw texture blob bytes served by hash.
//!
//! Minecraft launchers fetch `/textures/{hash}` on every skin reload and do
//! not reliably honor HTTP caching, so hot hashes get re-read from object
//! storage per request. Texture blobs are content-addressed (the hash is the
//! SHA-256 of the stored bytes), so a key can never resolve to different
//! bytes and no invalidation is needed. Hits skip the blob lookup, the
//! storage metadata call, and the stream read entirely.

use std::sync::{Arc, LazyLock};
use std::time::Duration as StdDuration;

use moka::future::Cache;

/// A cached texture blob: raw PNG bytes plus the content type reported by
/// object storage when the blob was read.
#[derive(Debug, Clone)]
pub(super) struct CachedTextureBytes {
    pub bytes: Arc<[u8]>,
    pub content_type: String,
}

/// Byte budget for the whole cache. Uploads are capped by
/// `yggdrasil_max_texture_upload_bytes` (4 MiB default), while typical
/// skin/cape PNGs are a few KiB, so this holds thousands of hot hashes.
const TEXTURE_BYTES_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Entries expire even when untouched; the cache is purely an accelerator
/// over immutable content-addressed blobs.
const TEXTURE_BYTES_CACHE_TTL_SECS: u64 = 3600;

static TEXTURE_BYTES: LazyLock<Cache<String, CachedTextureBytes>> = LazyLock::new(|| {
    Cache::builder()
        .max_capacity(TEXTURE_BYTES_CACHE_MAX_BYTES)
        .weigher(|_key, entry: &CachedTextureBytes| {
            u32::try_from(entry.bytes.len()).unwrap_or(u32::MAX)
        })
        .time_to_live(StdDuration::from_secs(TEXTURE_BYTES_CACHE_TTL_SECS))
        .build()
});

/// Returns the cached blob for `hash`, if resident.
pub(super) async fn get_texture_bytes(hash: &str) -> Option<CachedTextureBytes> {
    TEXTURE_BYTES.get(&hash.to_owned()).await
}

/// Inserts a freshly read texture blob into the cache.
pub(super) async fn store_texture_bytes(hash: &str, bytes: &[u8], content_type: &str) {
    TEXTURE_BYTES
        .insert(
            hash.to_owned(),
            CachedTextureBytes {
                bytes: Arc::from(bytes),
                content_type: content_type.to_owned(),
            },
        )
        .await;
}

/// Drops every cached entry; test isolation only.
pub(super) async fn clear_for_tests() {
    TEXTURE_BYTES.invalidate_all();
    TEXTURE_BYTES.run_pending_tasks().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stores_and_returns_texture_bytes() {
        let hash = "a".repeat(64);
        assert!(get_texture_bytes(&hash).await.is_none());

        store_texture_bytes(&hash, &[7, 8, 9], "image/png").await;
        let cached = get_texture_bytes(&hash)
            .await
            .expect("entry should be cached right after store");
        assert_eq!(&*cached.bytes, &[7, 8, 9]);
        assert_eq!(cached.content_type, "image/png");
    }

    #[tokio::test]
    async fn unknown_hashes_miss() {
        assert!(get_texture_bytes(&"b".repeat(64)).await.is_none());
    }
}
