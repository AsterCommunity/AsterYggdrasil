//! In-process LRU for rendered texture preview bytes.
//!
//! Preview PNGs are content-addressed and immutable: the storage key embeds
//! the texture hash and the spec-derived variant file name, so a key never
//! maps to different bytes within a process lifetime, and a render-spec
//! change simply starts using fresh keys. Serving hits from memory skips
//! the storage-layer existence probe and full object read, which cost two
//! network round trips per preview when texture storage runs on S3.
//!
//! Deliberately `moka::sync`: the values are pure memory, the operations are
//! microsecond-scale, and the sync variant carries no multi-thread-runtime
//! requirement (moka's future cache can deadlock on single-threaded tokio
//! runtimes, which is exactly what `#[actix_web::test]` spins up).

use std::sync::LazyLock;
use std::time::Duration as StdDuration;

use actix_web::web::Bytes;
use moka::sync::Cache;

/// Byte budget for the whole cache; previews are tens-of-KB PNGs, so this
/// holds thousands of hot entries before eviction kicks in.
const PREVIEW_BYTES_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Entries expire even when untouched; a longer lifetime is unnecessary
/// because the cache is purely an accelerator over immutable content.
const PREVIEW_BYTES_CACHE_TTL_SECS: u64 = 3600;

static PREVIEW_BYTES: LazyLock<Cache<String, Bytes>> = LazyLock::new(|| {
    Cache::builder()
        .max_capacity(PREVIEW_BYTES_CACHE_MAX_BYTES)
        .weigher(|_key, bytes: &Bytes| u32::try_from(bytes.len()).unwrap_or(u32::MAX))
        .time_to_live(StdDuration::from_secs(PREVIEW_BYTES_CACHE_TTL_SECS))
        .build()
});

/// Returns the cached preview PNG for `storage_key`, if resident.
///
/// The value is shared by reference count, so a hit allocates nothing.
pub(in crate::services::texture) fn get_preview_bytes(storage_key: &str) -> Option<Bytes> {
    PREVIEW_BYTES.get(&storage_key.to_owned())
}

/// Inserts a freshly read preview PNG into the cache.
pub(in crate::services::texture) fn store_preview_bytes(storage_key: &str, bytes: Bytes) {
    PREVIEW_BYTES.insert(storage_key.to_owned(), bytes);
}

/// Drops every cached entry; test isolation only.
#[cfg(any(test, feature = "test-support"))]
pub(in crate::services::texture) fn clear_for_tests() {
    PREVIEW_BYTES.invalidate_all();
    PREVIEW_BYTES.run_pending_tasks();
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::web::Bytes;

    #[test]
    fn stores_and_returns_preview_bytes() {
        let key = "unit-test/preview-cache/skin-front.png";
        assert!(get_preview_bytes(key).is_none());

        store_preview_bytes(key, Bytes::from_static(&[1, 2, 3]));
        let cached = get_preview_bytes(key).expect("entry should be cached right after store");
        assert_eq!(&cached[..], &[1, 2, 3]);
    }

    #[test]
    fn unknown_keys_miss() {
        assert!(get_preview_bytes("unit-test/preview-cache/missing.png").is_none());
    }
}
