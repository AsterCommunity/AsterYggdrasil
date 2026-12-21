//! In-process LRU for raw texture blob bytes served by hash.
//!
//! Minecraft launchers fetch `/textures/{hash}` on every skin reload and do
//! not reliably honor HTTP caching, so hot hashes get re-read from object
//! storage per request. Texture blobs are content-addressed (the hash is the
//! SHA-256 of the stored bytes), so a key can never resolve to different
//! bytes and no invalidation is needed. Hits skip the blob lookup, the
//! storage metadata call, and the stream read entirely.
//!
//! Deliberately `moka::sync`: the values are pure memory, the operations are
//! microsecond-scale, and the sync variant carries no multi-thread-runtime
//! requirement (moka's future cache can deadlock on single-threaded tokio
//! runtimes, which is exactly what `#[actix_web::test]` spins up).

use std::sync::LazyLock;
use std::time::Duration as StdDuration;

use actix_web::web::Bytes;
use moka::sync::Cache;

/// A cached texture blob: raw PNG bytes plus the content type reported by
/// object storage when the blob was read.
#[derive(Debug, Clone)]
pub(in crate::services::texture) struct CachedTextureBytes {
    pub bytes: Bytes,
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
///
/// The value is shared by reference count, so a hit allocates nothing.
pub(in crate::services::texture) fn get_texture_bytes(hash: &str) -> Option<CachedTextureBytes> {
    TEXTURE_BYTES.get(&hash.to_owned())
}

/// Inserts a freshly read texture blob into the cache.
pub(in crate::services::texture) fn store_texture_bytes(
    hash: &str,
    bytes: Bytes,
    content_type: &str,
) {
    TEXTURE_BYTES.insert(
        hash.to_owned(),
        CachedTextureBytes {
            bytes,
            content_type: content_type.to_owned(),
        },
    );
}

/// Drops the cached blob for `hash` when the texture row is deleted or
/// unbound: the bytes are immutable while the row exists, but the *resource
/// itself* can disappear, and a cached entry must not outlive it.
pub(in crate::services::texture) fn delete_texture_bytes(hash: &str) {
    TEXTURE_BYTES.invalidate(&hash.to_owned());
}

/// Drops every cached entry; test isolation only.
#[cfg(any(test, feature = "test-support"))]
pub(in crate::services::texture) fn clear_for_tests() {
    TEXTURE_BYTES.invalidate_all();
    TEXTURE_BYTES.run_pending_tasks();
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::web::Bytes;

    #[test]
    fn stores_and_returns_texture_bytes() {
        let hash = "a".repeat(64);
        assert!(get_texture_bytes(&hash).is_none());

        store_texture_bytes(&hash, Bytes::from_static(&[7, 8, 9]), "image/png");
        let cached = get_texture_bytes(&hash).expect("entry should be cached right after store");
        assert_eq!(&cached.bytes[..], &[7, 8, 9]);
        assert_eq!(cached.content_type, "image/png");
    }

    #[test]
    fn delete_drops_the_cached_entry() {
        let hash = "c".repeat(64);
        store_texture_bytes(&hash, Bytes::from_static(&[1]), "image/png");
        assert!(get_texture_bytes(&hash).is_some());

        delete_texture_bytes(&hash);
        assert!(
            get_texture_bytes(&hash).is_none(),
            "deleted texture must not be served from the byte cache"
        );
    }

    #[test]
    fn unknown_hashes_miss() {
        assert!(get_texture_bytes(&"b".repeat(64)).is_none());
    }
}
