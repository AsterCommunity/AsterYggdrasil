//! In-process LRU for rendered texture preview bytes.
//!
//! Preview PNGs are content-addressed and immutable: the storage key embeds
//! the texture hash and the spec-derived variant file name, so a key never
//! maps to different bytes within a process lifetime, and a render-spec
//! change simply starts using fresh keys. Serving hits from memory skips
//! the storage-layer existence probe and full object read, which cost two
//! network round trips per preview when texture storage runs on S3.

use std::sync::{Arc, LazyLock};
use std::time::Duration as StdDuration;

use moka::future::Cache;

/// Byte budget for the whole cache; previews are tens-of-KB PNGs, so this
/// holds thousands of hot entries before eviction kicks in.
const PREVIEW_BYTES_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Entries expire even when untouched; a longer lifetime is unnecessary
/// because the cache is purely an accelerator over immutable content.
const PREVIEW_BYTES_CACHE_TTL_SECS: u64 = 3600;

static PREVIEW_BYTES: LazyLock<Cache<String, Arc<[u8]>>> = LazyLock::new(|| {
    Cache::builder()
        .max_capacity(PREVIEW_BYTES_CACHE_MAX_BYTES)
        .weigher(|_key, bytes: &Arc<[u8]>| u32::try_from(bytes.len()).unwrap_or(u32::MAX))
        .time_to_live(StdDuration::from_secs(PREVIEW_BYTES_CACHE_TTL_SECS))
        .build()
});

/// Returns the cached preview PNG for `storage_key`, if resident.
pub(super) async fn get_preview_bytes(storage_key: &str) -> Option<Arc<[u8]>> {
    PREVIEW_BYTES.get(&storage_key.to_owned()).await
}

/// Inserts a freshly read preview PNG into the cache.
pub(super) async fn store_preview_bytes(storage_key: &str, bytes: &[u8]) {
    PREVIEW_BYTES
        .insert(storage_key.to_owned(), Arc::from(bytes))
        .await;
}

/// Drops every cached entry; test isolation only.
pub(super) async fn clear_for_tests() {
    PREVIEW_BYTES.invalidate_all();
    PREVIEW_BYTES.run_pending_tasks().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stores_and_returns_preview_bytes() {
        let key = "unit-test/preview-cache/skin-front.png";
        assert!(get_preview_bytes(key).await.is_none());

        store_preview_bytes(key, &[1, 2, 3]).await;
        let cached = get_preview_bytes(key)
            .await
            .expect("entry should be cached right after store");
        assert_eq!(&*cached, &[1, 2, 3]);
    }

    #[tokio::test]
    async fn unknown_keys_miss() {
        assert!(
            get_preview_bytes("unit-test/preview-cache/missing.png")
                .await
                .is_none()
        );
    }
}
