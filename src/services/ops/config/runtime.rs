//! Runtime synchronization for system configuration changes.
//!
//! Yggdrasil stores configuration values in its own database tables, but
//! multi-process deployments need one shared reload signal when an admin API
//! mutation happens on a different node. This module keeps that signal
//! transport-neutral at the service boundary: Redis pub/sub is only the
//! transport, while every receiver reloads from the authoritative database.

use std::sync::Arc;

use aster_forge_config::{
    ConfigCheck, ConfigReloadObservation, ConfigSyncConnectionObservation, ConfigSyncRuntime,
};
use aster_forge_metrics::SharedMetricsRecorder;
use tokio_util::sync::CancellationToken;

use crate::errors::{AsterError, Result};
use crate::runtime::{DatabaseRuntimeState, MetricsRuntimeState, RuntimeConfigRuntimeState};

/// Runs the config reload subscription worker until shutdown. Besides the
/// notifications, it compares the cached configuration with the database
/// about every 3 minutes, so a change whose notification was lost still
/// applies. Every reload rebuilds the whole cache, so nothing here depends on
/// the keys a notification names.
pub async fn run_config_reload_subscription<S>(
    state: Arc<S>,
    runtime: ConfigSyncRuntime,
    shutdown: CancellationToken,
) -> Result<()>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + MetricsRuntimeState
        + Send
        + Sync
        + 'static,
{
    let reload_metrics = state.metrics().clone();
    let reload_observer = move |observation: ConfigReloadObservation| {
        record_config_reload_observation(&reload_metrics, observation);
    };
    let connection_metrics = state.metrics().clone();
    let connection_observer = move |observation: ConfigSyncConnectionObservation| {
        connection_metrics.record_application_event(
            "config_sync",
            observation.state.as_label(),
            "ok",
        );
    };
    let reconcile_state = state.clone();
    let check_state = state.clone();

    runtime
        .reload_subscription(
            ConfigCheck {
                store: &check_state.forge_stores().system_config,
                cache: check_state.runtime_config().values(),
            },
            move || {
                let state = reconcile_state.clone();
                async move {
                    tracing::debug!(
                        "reconciling runtime config after config sync subscription connected"
                    );
                    reload_runtime_config_from_writer(state.as_ref()).await
                }
            },
            move |message| {
                let state = state.clone();
                async move {
                    tracing::debug!(
                        keys = ?message.keys,
                        origin_runtime_id = %message.origin_runtime_id,
                        "reloading runtime config after remote config sync notification"
                    );
                    reload_runtime_config_from_writer(state.as_ref()).await
                }
            },
        )
        .reload_observer(&reload_observer)
        .connection_observer(&connection_observer)
        .run(shutdown)
        .await
        .map_err(map_config_core_error)
}

async fn reload_runtime_config_from_writer<S>(
    state: &S,
) -> std::result::Result<(), aster_forge_config::ConfigCoreError>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    state
        .runtime_config()
        .reload(&state.forge_stores().system_config)
        .await
        .map(drop)
        .map_err(aster_forge_config::ConfigCoreError::store)
}

fn record_config_reload_observation(
    metrics: &SharedMetricsRecorder,
    observation: ConfigReloadObservation,
) {
    metrics.record_config_reload(
        observation.source,
        observation.decision.as_label(),
        observation.status,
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

    use crate::runtime::clock::Clock;
    use aster_forge_config::SystemConfigUpsert;
    use sea_orm::DatabaseConnection;

    use crate::db::ForgeStores;
    use crate::runtime::{ClockRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState};

    struct ReloadState {
        writer: DatabaseConnection,
        reader: DatabaseConnection,
        stores: ForgeStores,
        clock: Clock,
        runtime_config: Arc<crate::config::RuntimeConfig>,
    }

    impl ClockRuntimeState for ReloadState {
        fn clock(&self) -> &Clock {
            &self.clock
        }
    }

    impl DatabaseRuntimeState for ReloadState {
        fn writer_db(&self) -> &DatabaseConnection {
            &self.writer
        }

        fn reader_db(&self) -> &DatabaseConnection {
            &self.reader
        }

        fn forge_stores(&self) -> &ForgeStores {
            &self.stores
        }
    }

    impl RuntimeConfigRuntimeState for ReloadState {
        fn runtime_config(&self) -> &Arc<crate::config::RuntimeConfig> {
            &self.runtime_config
        }
    }

    fn title(value: &str) -> SystemConfigUpsert<'_> {
        SystemConfigUpsert {
            key: crate::config::definitions::BRANDING_TITLE_KEY,
            value,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        }
    }

    #[tokio::test]
    async fn reconcile_reloads_authoritative_writer_database() {
        let writer = crate::runtime::test_support::memory_database().await;
        let reader = crate::runtime::test_support::memory_database().await;
        writer
            .stores
            .system_config
            .upsert(title("Writer Title"))
            .await
            .expect("writer config should persist");
        reader
            .stores
            .system_config
            .upsert(title("Stale Reader Title"))
            .await
            .expect("reader config should persist");
        let state = ReloadState {
            writer: writer.db,
            reader: reader.db,
            stores: writer.stores,
            clock: Clock::new(Arc::new(aster_forge_utils::time::SystemClock)),
            runtime_config: Arc::new(crate::config::RuntimeConfig::new()),
        };

        super::reload_runtime_config_from_writer(&state)
            .await
            .expect("writer reconcile should succeed");

        assert_eq!(
            state
                .runtime_config
                .get(crate::config::definitions::BRANDING_TITLE_KEY)
                .as_deref(),
            Some("Writer Title")
        );
    }
}
