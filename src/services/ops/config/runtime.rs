//! Runtime synchronization for system configuration changes.
//!
//! Yggdrasil stores configuration values in its own database tables, but
//! multi-process deployments need one shared reload signal when an admin API
//! mutation happens on a different node. This module keeps that signal
//! transport-neutral at the service boundary: Redis pub/sub is only the
//! transport, while every receiver reloads from the authoritative database.

use std::sync::Arc;

use aster_forge_config::ConfigCoreError;
use aster_forge_config::system::{ConfigCheck, ConfigReloadObservation, ConfigSyncRuntime};
use aster_forge_events::EventConnectionObservation;
use aster_forge_metrics::SharedMetricsRecorder;
use tokio_util::sync::CancellationToken;

use crate::errors::{AsterError, Result};
use crate::runtime::{MetricsRuntimeState, RuntimeConfigRuntimeState};

/// Runs the config reload subscription worker until shutdown.
///
/// Every reload, whether a notification, the reconcile after a reconnect or a difference the
/// periodic check found, loads every stored row into the runtime config's cache from the store
/// connected to the writer; the derived values follow the cache by themselves.
pub async fn run_config_reload_subscription<S>(
    state: Arc<S>,
    runtime: ConfigSyncRuntime,
    shutdown: CancellationToken,
) -> Result<()>
where
    S: RuntimeConfigRuntimeState + MetricsRuntimeState + Send + Sync + 'static,
{
    let reload_metrics = state.metrics().clone();
    let reload_observer = move |observation: ConfigReloadObservation| {
        record_config_reload_observation(&reload_metrics, observation);
    };
    let connection_metrics = state.metrics().clone();
    let connection_observer = move |observation: EventConnectionObservation| {
        connection_metrics.record_application_event(
            "config_sync",
            observation.state.as_label(),
            "ok",
        );
    };
    let store = state.system_config();
    let cache = state.runtime_config().values().as_ref();
    let load_all = || async move {
        let changed = cache.replace(store.list_all().await.map_err(ConfigCoreError::store)?);
        tracing::debug!(changed = changed.len(), "reloaded runtime config");
        Ok::<(), ConfigCoreError>(())
    };

    runtime
        .reload_subscription(ConfigCheck { store, cache }, load_all, |message| {
            tracing::debug!(
                keys = ?message.keys,
                origin_runtime_id = %message.origin_runtime_id,
                "reloading runtime config after a config sync notification"
            );
            load_all()
        })
        .reload_observer(&reload_observer)
        .connection_observer(&connection_observer)
        .run(shutdown)
        .await
        .map_err(map_config_core_error)
}

fn record_config_reload_observation(
    metrics: &SharedMetricsRecorder,
    observation: ConfigReloadObservation,
) {
    metrics.record_config_reload(
        observation.source.as_label(),
        observation.decision.as_label(),
        observation.status.as_label(),
        observation.changed_keys,
        observation.duration_seconds,
    );
}

pub(crate) fn map_config_core_error(error: aster_forge_config::ConfigCoreError) -> AsterError {
    AsterError::internal_error(format!("config sync failed: {error}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use aster_forge_config::system::ConfigSyncConfig;
    use sea_orm::DatabaseConnection;

    use crate::runtime::{DatabaseRuntimeState, RuntimeConfigRuntimeState};

    struct ReloadState {
        writer: DatabaseConnection,
        reader: DatabaseConnection,
        runtime_config: Arc<crate::config::RuntimeConfig>,
    }

    impl DatabaseRuntimeState for ReloadState {
        fn writer_db(&self) -> &DatabaseConnection {
            &self.writer
        }

        fn reader_db(&self) -> &DatabaseConnection {
            &self.reader
        }
    }

    impl RuntimeConfigRuntimeState for ReloadState {
        fn runtime_config(&self) -> &Arc<crate::config::RuntimeConfig> {
            &self.runtime_config
        }
    }

    #[test]
    fn config_sync_settings_are_disabled_by_default() {
        let runtime = aster_forge_config::build_config_sync_runtime(
            &ConfigSyncConfig::default(),
            super::CONFIG_RELOAD_NAMESPACE,
        )
        .expect("default config sync should be valid");

        assert!(!runtime.enabled());
        assert_eq!(runtime.namespace(), "aster_yggdrasil");
        assert!(runtime.runtime_id().starts_with("runtime-"));
    }

    #[test]
    fn redis_config_sync_requires_endpoint() {
        let result = aster_forge_config::build_config_sync_runtime(
            &ConfigSyncConfig {
                backend: aster_forge_config::CONFIG_SYNC_BACKEND_REDIS.to_string(),
                endpoint: String::new().into(),
                topic: "aster.test".to_string(),
            },
            super::CONFIG_RELOAD_NAMESPACE,
        );
        let Err(error) = result else {
            panic!("redis config sync without endpoint should fail");
        };

        assert!(
            error
                .to_string()
                .contains("config_sync.endpoint is required")
        );
    }

    #[tokio::test]
    async fn reconcile_reloads_authoritative_writer_database() {
        let writer = sea_orm::Database::connect("sqlite::memory:")
            .await
            .expect("writer database should connect");
        let reader = sea_orm::Database::connect("sqlite::memory:")
            .await
            .expect("reader database should connect");
        aster_yggdrasil_migration::Migrator::run(
            &writer,
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::client_secret_keys(),
        )
        .await
        .expect("writer migrations should succeed");
        aster_yggdrasil_migration::Migrator::run(
            &reader,
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::client_secret_keys(),
        )
        .await
        .expect("reader migrations should succeed");
        crate::db::repository::system_config_repo::upsert_with_options(
            &writer,
            crate::config::definitions::BRANDING_TITLE.key(),
            "Writer Title",
            None,
            None,
        )
        .await
        .expect("writer config should persist");
        crate::db::repository::system_config_repo::upsert_with_options(
            &reader,
            crate::config::definitions::BRANDING_TITLE.key(),
            "Stale Reader Title",
            None,
            None,
        )
        .await
        .expect("reader config should persist");
        let state = ReloadState {
            writer,
            reader,
            runtime_config: Arc::new(crate::config::RuntimeConfig::new()),
        };

        super::reload_runtime_config_from_writer(&state)
            .await
            .expect("writer reconcile should succeed");

        assert_eq!(
            state
                .runtime_config
                .get(crate::config::definitions::BRANDING_TITLE.key())
                .as_deref(),
            Some("Writer Title")
        );
    }
}
