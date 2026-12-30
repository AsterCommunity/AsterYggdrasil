//! Instrumentation decorator for [`TextureStore`]: records one operation counter and one
//! duration histogram observation per backend call, labelled by driver, operation and
//! outcome (`success`, `not_found`, `failure`).

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use aster_yggdrasil_metrics::SharedMetricsRecorder;
use aster_yggdrasil_texture_storage::{
    ObjectBlobMetadata, TextureStore, TextureStoreError, TextureStoreResult,
};
use async_trait::async_trait;
use tokio::io::AsyncRead;

/// Wraps a concrete texture store with product storage metrics.
pub(super) struct MetricsTextureStore {
    inner: Arc<dyn TextureStore>,
    metrics: SharedMetricsRecorder,
    driver: &'static str,
}

impl MetricsTextureStore {
    pub(super) fn new(inner: Arc<dyn TextureStore>, metrics: SharedMetricsRecorder) -> Self {
        let driver = inner.backend_name();
        Self {
            inner,
            metrics,
            driver,
        }
    }

    fn record<T>(&self, operation: &'static str, started: Instant, result: &TextureStoreResult<T>) {
        let status = match result {
            Ok(_) => "success",
            Err(TextureStoreError::NotFound { .. }) => "not_found",
            Err(TextureStoreError::Backend { .. } | TextureStoreError::InvalidKey { .. }) => {
                "failure"
            }
        };
        self.metrics.record_texture_storage_operation(
            self.driver,
            operation,
            status,
            started.elapsed().as_secs_f64(),
        );
    }
}

#[async_trait]
impl TextureStore for MetricsTextureStore {
    fn backend_name(&self) -> &'static str {
        self.driver
    }

    async fn put_file(&self, storage_key: &str, local_path: &Path) -> TextureStoreResult<String> {
        let started = Instant::now();
        let result = self.inner.put_file(storage_key, local_path).await;
        self.record("put_file", started, &result);
        result
    }

    async fn get_stream(
        &self,
        storage_key: &str,
    ) -> TextureStoreResult<Box<dyn AsyncRead + Unpin + Send>> {
        let started = Instant::now();
        let result = self.inner.get_stream(storage_key).await;
        self.record("get_stream", started, &result);
        result
    }

    async fn delete(&self, storage_key: &str) -> TextureStoreResult<()> {
        let started = Instant::now();
        let result = self.inner.delete(storage_key).await;
        self.record("delete", started, &result);
        result
    }

    async fn exists(&self, storage_key: &str) -> TextureStoreResult<bool> {
        let started = Instant::now();
        let result = self.inner.exists(storage_key).await;
        self.record("exists", started, &result);
        result
    }

    async fn metadata(&self, storage_key: &str) -> TextureStoreResult<ObjectBlobMetadata> {
        let started = Instant::now();
        let result = self.inner.metadata(storage_key).await;
        self.record("metadata", started, &result);
        result
    }

    async fn list_keys(&self, prefix: &str) -> TextureStoreResult<Vec<String>> {
        let started = Instant::now();
        let result = self.inner.list_keys(prefix).await;
        self.record("list_keys", started, &result);
        result
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use aster_yggdrasil_metrics::{MetricsRecorder, SharedMetricsRecorder};
    use aster_yggdrasil_texture_storage::{
        TextureStorageConfig, TextureStore as _, TextureStoreError,
    };

    use crate::texture_storage::create_texture_store;

    #[derive(Default)]
    struct Recorded {
        operations: Mutex<Vec<(String, String, String)>>,
    }

    impl MetricsRecorder for Recorded {
        fn enabled(&self) -> bool {
            true
        }

        fn record_texture_storage_operation(
            &self,
            driver: &'static str,
            operation: &'static str,
            status: &'static str,
            duration_seconds: f64,
        ) {
            assert!(duration_seconds >= 0.0);
            if let Ok(mut operations) = self.operations.lock() {
                operations.push((driver.to_owned(), operation.to_owned(), status.to_owned()));
            }
        }
    }

    #[tokio::test]
    async fn local_operations_record_status_and_labels() {
        let root = aster_forge_test::temp::TestTempDir::new("texture-storage-metrics");
        let base: PathBuf = root.path().to_path_buf();
        let config = TextureStorageConfig {
            backend: "local".to_string(),
            local_root: base.join("store").to_string_lossy().into_owned(),
            ..TextureStorageConfig::default()
        };
        let recorder = Arc::new(Recorded::default());
        let metrics: SharedMetricsRecorder = recorder.clone();
        let store = create_texture_store(&config, &metrics).unwrap();
        assert_eq!(store.backend_name(), "local");

        let source = base.join("source.png");
        std::fs::write(&source, b"png").unwrap();
        store.put_file("textures/aa/bb.png", &source).await.unwrap();
        assert!(store.exists("textures/aa/bb.png").await.unwrap());
        assert!(store.metadata("textures/aa/bb.png").await.is_ok());
        store.delete("textures/aa/bb.png").await.unwrap();

        let missing = store.get_stream("textures/aa/missing.png").await;
        assert!(matches!(missing, Err(TextureStoreError::NotFound { .. })));
        assert!(store.list_keys("textures").await.unwrap().is_empty());
        let operations = recorder.operations.lock().unwrap().clone();
        for expected in [
            ("local", "put_file", "success"),
            ("local", "exists", "success"),
            ("local", "metadata", "success"),
            ("local", "delete", "success"),
            ("local", "get_stream", "not_found"),
            ("local", "list_keys", "success"),
        ] {
            assert!(
                operations.contains(&(
                    expected.0.to_string(),
                    expected.1.to_string(),
                    expected.2.to_string()
                )),
                "missing {expected:?} in {operations:?}"
            );
        }
    }

    struct FailingStore {
        driver: &'static str,
    }

    #[async_trait::async_trait]
    impl aster_yggdrasil_texture_storage::TextureStore for FailingStore {
        fn backend_name(&self) -> &'static str {
            self.driver
        }

        async fn put_file(
            &self,
            _storage_key: &str,
            _local_path: &std::path::Path,
        ) -> aster_yggdrasil_texture_storage::TextureStoreResult<String> {
            Err(TextureStoreError::Backend {
                context: "s3 unavailable".to_string(),
            })
        }

        async fn get_stream(
            &self,
            _storage_key: &str,
        ) -> aster_yggdrasil_texture_storage::TextureStoreResult<
            Box<dyn tokio::io::AsyncRead + Unpin + Send>,
        > {
            Err(TextureStoreError::InvalidKey {
                reason: "bad key".to_string(),
            })
        }

        async fn delete(
            &self,
            _storage_key: &str,
        ) -> aster_yggdrasil_texture_storage::TextureStoreResult<()> {
            Ok(())
        }

        async fn exists(
            &self,
            _storage_key: &str,
        ) -> aster_yggdrasil_texture_storage::TextureStoreResult<bool> {
            Ok(false)
        }

        async fn metadata(
            &self,
            _storage_key: &str,
        ) -> aster_yggdrasil_texture_storage::TextureStoreResult<
            aster_yggdrasil_texture_storage::ObjectBlobMetadata,
        > {
            Err(TextureStoreError::NotFound {
                context: "missing object".to_string(),
            })
        }

        async fn list_keys(
            &self,
            _prefix: &str,
        ) -> aster_yggdrasil_texture_storage::TextureStoreResult<Vec<String>> {
            Ok(Vec::new())
        }
    }

    /// Every error class maps to its stable status label and the decorator
    /// preserves the wrapped backend's driver name (including `s3` without a
    /// live object store).
    #[tokio::test]
    async fn failure_not_found_and_s3_driver_are_labelled() {
        let recorder = Arc::new(Recorded::default());
        let metrics: SharedMetricsRecorder = recorder.clone();
        let store =
            super::MetricsTextureStore::new(Arc::new(FailingStore { driver: "s3" }), metrics);
        assert_eq!(store.backend_name(), "s3");

        let base = aster_forge_test::temp::TestTempDir::new("texture-storage-metrics-s3");
        let source = base.path().join("source.png");
        std::fs::write(&source, b"png").unwrap();
        assert!(matches!(
            store.put_file("textures/aa/bb.png", &source).await,
            Err(TextureStoreError::Backend { .. })
        ));
        assert!(matches!(
            store.get_stream("textures/aa/bb.png").await,
            Err(TextureStoreError::InvalidKey { .. })
        ));
        assert!(matches!(
            store.metadata("textures/aa/bb.png").await,
            Err(TextureStoreError::NotFound { .. })
        ));
        store.delete("textures/aa/bb.png").await.unwrap();
        assert!(!store.exists("textures/aa/bb.png").await.unwrap());
        assert!(store.list_keys("textures").await.unwrap().is_empty());

        let operations = recorder.operations.lock().unwrap().clone();
        for expected in [
            ("s3", "put_file", "failure"),
            ("s3", "get_stream", "failure"),
            ("s3", "metadata", "not_found"),
            ("s3", "delete", "success"),
            ("s3", "exists", "success"),
            ("s3", "list_keys", "success"),
        ] {
            assert!(
                operations.contains(&(
                    expected.0.to_string(),
                    expected.1.to_string(),
                    expected.2.to_string()
                )),
                "missing {expected:?} in {operations:?}"
            );
        }
    }
}
