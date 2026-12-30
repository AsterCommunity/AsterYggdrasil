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
use aster_yggdrasil_metrics::SharedMetricsRecorder;
use tokio_util::sync::CancellationToken;

use crate::errors::{AsterError, Result};
use crate::runtime::{
    AccountRuntimeState, CaptchaRuntimeState, MetricsRuntimeState, RuntimeConfigRuntimeState,
};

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
    S: RuntimeConfigRuntimeState
        + CaptchaRuntimeState
        + MetricsRuntimeState
        + AccountRuntimeState
        + Send
        + Sync
        + 'static,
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
    let runtime_config = state.runtime_config();
    let cache = runtime_config.values().as_ref();
    let accounts = state.accounts();
    let captcha_state = state.as_ref();
    let load_all = || async move {
        let changed = cache.replace(store.list_all().await.map_err(ConfigCoreError::store)?);
        tracing::debug!(changed = changed.len(), "reloaded runtime config");
        // The account flows hold their policy: hand them the reloaded one.
        accounts.refresh_flow_policy(runtime_config);
        crate::services::auth::captcha::refresh_policy(captcha_state);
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
    use std::time::Duration;

    use aster_forge_config::system::{
        ConfigSyncConfig, ConfigSyncRuntime, InMemoryConfigNotifier, SharedConfigChangeNotifier,
        SyncConfigSnapshot, SystemConfigUpsert,
    };
    use aster_forge_utils::id::RuntimeId;
    use tokio_util::sync::CancellationToken;

    use crate::config::PRODUCT_NAMESPACE;
    use crate::config::branding::BRANDING_TITLE;
    use crate::config::definitions::{CONFIG_REGISTRY, Product};
    use crate::runtime::test_support;

    #[test]
    fn config_sync_settings_are_disabled_by_default() {
        let runtime = aster_forge_config::system::build_config_sync_runtime(
            &ConfigSyncConfig::default(),
            PRODUCT_NAMESPACE,
            RuntimeId::generate(),
        )
        .expect("default config sync should be valid");

        assert!(!runtime.enabled());
        assert_eq!(runtime.namespace(), &PRODUCT_NAMESPACE);
    }

    /// The subscription's reconcile loads the rows stored behind the cache's back from the
    /// store, so a row another instance wrote reaches this instance's derived values.
    #[tokio::test]
    async fn reconcile_loads_rows_written_behind_the_cache() {
        let state = Arc::new(test_support::setup_state().await);
        let store = state.system_config();
        let lookup = SyncConfigSnapshot::<Product>::from_configs(store.list_all().await.unwrap());
        store
            .upsert(SystemConfigUpsert {
                value: CONFIG_REGISTRY
                    .storage_value(&lookup, BRANDING_TITLE.key(), "Writer Title")
                    .unwrap(),
                visibility: None,
                sensitivity: None,
                updated_by: None,
            })
            .await
            .unwrap();
        assert_ne!(state.runtime_config().branding().title, "Writer Title");

        let runtime = ConfigSyncRuntime::new(
            PRODUCT_NAMESPACE,
            RuntimeId::generate(),
            Arc::new(InMemoryConfigNotifier::new(16)) as SharedConfigChangeNotifier,
        );
        let shutdown = CancellationToken::new();
        let worker = tokio::spawn(super::run_config_reload_subscription(
            Arc::clone(&state),
            runtime,
            shutdown.clone(),
        ));
        tokio::time::timeout(Duration::from_secs(5), async {
            while state.runtime_config().branding().title != "Writer Title" {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the reconcile should load the stored title");

        shutdown.cancel();
        worker
            .await
            .expect("the subscription task should join")
            .expect("the subscription should stop cleanly");
    }
}
