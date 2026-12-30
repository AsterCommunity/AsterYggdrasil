//! Generic health and readiness checks.

mod audit;
mod logging;

use crate::errors::{AsterError, Result};
use crate::runtime::{
    AppConfigRuntimeState, AuditRuntimeState, CacheRuntimeState, DatabaseRuntimeState,
    HealthCheckRuntimeState, LoggingRuntimeState, MetricsRuntimeState,
};
use aster_forge_cache::CacheHealthComponent;
use aster_forge_runtime::{
    DatabaseHealthComponent, HealthCheckScope, HealthStatus, RuntimeComponentBundle,
    RuntimeComponentRegistry, SystemHealthReport,
};

pub use audit::{AUDIT_HEALTH_CHECK, AuditWriterHealthComponent};
pub use logging::{LOGGING_HEALTH_CHECK, LoggingHealthComponent};

/// Readiness gate: checks database and cache and fails closed on unhealthy
/// components. A degraded cache is tolerated only for single deployments
/// that run their own runtime and can fall back to memory.
pub async fn check_ready<S>(state: &S) -> Result<()>
where
    S: DatabaseRuntimeState + AppConfigRuntimeState + CacheRuntimeState + MetricsRuntimeState,
{
    tracing::debug!("running readiness check");
    let mut report = run_health_scope(
        HealthCheckScope::Readiness,
        DatabaseHealthComponent::new(state.reader_db().clone()),
    )
    .await;
    if report.has_issues() {
        record_health_metrics(state.metrics(), HealthCheckScope::Readiness, &report);
        return Err(AsterError::database_connection(report.issue_details()));
    }

    let cache_report = aster_forge_cache::check_cache_component(state.cache().as_ref()).await;
    let cache_status = cache_report.status;
    let cache_message = cache_report.message.clone();
    report.components.push(cache_report);
    record_health_metrics(state.metrics(), HealthCheckScope::Readiness, &report);

    match cache_status {
        HealthStatus::Healthy => {}
        HealthStatus::Degraded if !state.config().deployment.requires_shared_runtime() => {
            tracing::warn!(
                cache_status = cache_status.as_str(),
                cache_message,
                "single deployment readiness accepted degraded cache fallback"
            );
        }
        HealthStatus::Degraded | HealthStatus::Unhealthy => {
            return Err(AsterError::runtime_unavailable_retryable(cache_message));
        }
    }

    Ok(())
}

/// Runs the full diagnostics health scope over every registered component
/// and records the report as metrics; backs health-check runtime tasks.
pub async fn run_system_health_checks<S>(state: &S) -> SystemHealthReport
where
    S: DatabaseRuntimeState
        + AppConfigRuntimeState
        + CacheRuntimeState
        + MetricsRuntimeState
        + AuditRuntimeState
        + LoggingRuntimeState
        + HealthCheckRuntimeState,
{
    tracing::debug!("running system health checks");
    let report =
        run_health_scope(HealthCheckScope::Diagnostics, core_health_component(state)).await;
    record_health_metrics(state.metrics(), HealthCheckScope::Diagnostics, &report);
    tracing::debug!(
        component_count = report.components.len(),
        unhealthy_count = report
            .components
            .iter()
            .filter(|component| matches!(component.status, HealthStatus::Unhealthy))
            .count(),
        degraded_count = report
            .components
            .iter()
            .filter(|component| matches!(component.status, HealthStatus::Degraded))
            .count(),
        "completed system health checks"
    );
    report
}

/// Bundles the core component checks (database, cache, audit writer, log
/// outputs) into one registration for the runtime health registry; callers
/// can compose it with their own extra components. The log outputs report in
/// diagnostics only: a dropped log line is an extreme sink failure, not a
/// reason to pull the instance out of service.
pub fn core_health_component<S>(state: &S) -> impl RuntimeComponentBundle + use<S>
where
    S: DatabaseRuntimeState
        + CacheRuntimeState
        + AuditRuntimeState
        + LoggingRuntimeState
        + HealthCheckRuntimeState,
{
    let database = DatabaseHealthComponent::new(state.reader_db().clone());
    let cache = CacheHealthComponent::new(state.cache().clone());
    let audit_writer = AuditWriterHealthComponent::new(
        state.audit_writer().clone(),
        state.audit_health_checkpoint().clone(),
    );
    let logging = LoggingHealthComponent::new(
        state.logging_health().clone(),
        state.logging_sink_baseline().clone(),
    );

    move |registry: &mut RuntimeComponentRegistry| {
        registry
            .register_bundle(database)
            .register_bundle(cache)
            .register_bundle(audit_writer)
            .register_bundle(logging);
    }
}

async fn run_health_scope<B>(scope: HealthCheckScope, bundle: B) -> SystemHealthReport
where
    B: RuntimeComponentBundle,
{
    let mut registry = RuntimeComponentRegistry::new();
    registry.register_bundle(bundle);
    registry.run_health(scope).await
}

fn record_health_metrics(
    metrics: &aster_yggdrasil_metrics::SharedMetricsRecorder,
    scope: HealthCheckScope,
    report: &SystemHealthReport,
) {
    #[cfg(any(feature = "metrics", feature = "otlp-metrics"))]
    metrics
        .forge_recorder()
        .record_health(scope.as_str(), report);

    #[cfg(not(any(feature = "metrics", feature = "otlp-metrics")))]
    let _ = (metrics, scope, report);
}

/// System information shown to authenticated admin clients.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct SystemInfoResponse {
    /// Crate version of the running build.
    pub version: String,
    /// Build timestamp of the running binary.
    pub build_time: String,
    /// Seconds the current process has been serving.
    pub uptime_seconds: u64,
}

/// Builds the system info payload from the crate version, configured build
/// time, and process uptime.
pub fn system_info_response(state: &crate::runtime::AppState) -> SystemInfoResponse {
    SystemInfoResponse {
        version: env!("CARGO_PKG_VERSION").to_string(),
        build_time: compile_time().to_string(),
        uptime_seconds: state.uptime().as_secs(),
    }
}

#[inline]
pub(crate) fn compile_time() -> &'static str {
    option_env!("ASTER_BUILD_TIME").unwrap_or("unknown")
}

#[cfg(test)]
mod tests {
    use super::{HealthStatus, core_health_component};
    use crate::config::Config;
    use crate::runtime::{
        AppConfigRuntimeState, AuditRuntimeState, CacheRuntimeState, DatabaseRuntimeState,
        HealthCheckRuntimeState, LoggingHealth, LoggingRuntimeState, MetricsRuntimeState,
    };
    use aster_forge_cache::CacheBackend;
    use aster_forge_db::DatabaseConfig;
    use sea_orm::DatabaseConnection;
    use std::sync::Arc;

    struct HealthState {
        db: DatabaseConnection,
        clock: aster_forge_db::clock::Clock,
        config: Arc<Config>,
        cache: Arc<dyn CacheBackend>,
        metrics: aster_yggdrasil_metrics::SharedMetricsRecorder,
        audit_store: aster_forge_audit::AuditLogStore,
        audit_writer: Arc<aster_forge_audit::AuditWriter>,
        logging_health: LoggingHealth,
        audit_health_checkpoint: Arc<std::sync::Mutex<aster_forge_audit::AuditWriterCheckpoint>>,
        logging_sink_baseline: Arc<std::sync::Mutex<aster_forge_logging::SinkHealth>>,
    }

    impl DatabaseRuntimeState for HealthState {
        fn writer_db(&self) -> &DatabaseConnection {
            &self.db
        }

        fn reader_db(&self) -> &DatabaseConnection {
            &self.db
        }

        fn clock(&self) -> &aster_forge_db::clock::Clock {
            &self.clock
        }
    }

    impl AppConfigRuntimeState for HealthState {
        fn config(&self) -> &Arc<Config> {
            &self.config
        }
    }

    impl CacheRuntimeState for HealthState {
        fn cache(&self) -> &Arc<dyn CacheBackend> {
            &self.cache
        }
    }

    impl MetricsRuntimeState for HealthState {
        fn metrics(&self) -> &aster_yggdrasil_metrics::SharedMetricsRecorder {
            &self.metrics
        }
    }

    impl LoggingRuntimeState for HealthState {
        fn logging_health(&self) -> &LoggingHealth {
            &self.logging_health
        }
    }

    impl HealthCheckRuntimeState for HealthState {
        fn audit_health_checkpoint(
            &self,
        ) -> &Arc<std::sync::Mutex<aster_forge_audit::AuditWriterCheckpoint>> {
            &self.audit_health_checkpoint
        }

        fn logging_sink_baseline(&self) -> &Arc<std::sync::Mutex<aster_forge_logging::SinkHealth>> {
            &self.logging_sink_baseline
        }
    }

    fn audit_checkpoint(
        writer: &aster_forge_audit::AuditWriter,
    ) -> Arc<std::sync::Mutex<aster_forge_audit::AuditWriterCheckpoint>> {
        Arc::new(std::sync::Mutex::new(writer.checkpoint()))
    }

    fn logging_baseline() -> Arc<std::sync::Mutex<aster_forge_logging::SinkHealth>> {
        Arc::new(std::sync::Mutex::new(
            aster_forge_logging::SinkHealth::default(),
        ))
    }

    impl AuditRuntimeState for HealthState {
        fn audit_store(&self) -> &aster_forge_audit::AuditLogStore {
            &self.audit_store
        }

        fn audit_writer(&self) -> &Arc<aster_forge_audit::AuditWriter> {
            &self.audit_writer
        }
    }

    /// A Redis cache that started while Redis was unreachable: it serves from its local memory
    /// fallback, so its health check is degraded.
    async fn redis_on_local_fallback() -> Arc<dyn CacheBackend> {
        let config = aster_forge_cache::CacheConfig {
            backend: "redis".to_string(),
            endpoint: "redis://127.0.0.1:1/0".into(),
            ..aster_forge_cache::CacheConfig::default()
        };
        aster_forge_cache::create_cache(
            &config,
            aster_forge_cache::CacheBackendFailurePolicy::FallbackToMemory,
            aster_forge_cache::CacheMetrics::disabled(),
        )
        .await
        .expect("an unreachable Redis should start on its local fallback")
    }

    async fn audit_writer_for() -> (
        aster_forge_audit::AuditLogStore,
        Arc<aster_forge_audit::AuditWriter>,
    ) {
        use aster_forge_db::schema::ForgeStore as _;
        let database = crate::runtime::test_support::connect_in_memory().await;
        let store = aster_forge_audit::AuditLogStore::connect(
            &database.ready,
            aster_forge_db::DbHandles::single(database.db.clone()),
        )
        .expect("the test audit store should connect");
        let writer = Arc::new(aster_forge_audit::AuditWriter::new(store.clone()));
        (store, writer)
    }

    #[tokio::test]
    async fn core_health_component_registers_database_cache_audit_and_logging_components() {
        let db = crate::db::connection::open_test_writer(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        let config = Arc::new(Config::default());
        let cache: Arc<dyn CacheBackend> = Arc::new(aster_forge_cache::MemoryCache::new(
            60,
            aster_forge_cache::CacheMetrics::disabled(),
        ));
        let (audit_store, audit_writer) = audit_writer_for().await;
        let audit_health_checkpoint = audit_checkpoint(&audit_writer);
        let state = HealthState {
            audit_store,
            audit_writer,
            logging_health: Arc::new(aster_forge_logging::SinkHealth::default),
            audit_health_checkpoint,
            logging_sink_baseline: logging_baseline(),
            db,
            clock: crate::runtime::clock::system_clock(),
            config,
            cache,
            metrics: aster_yggdrasil_metrics::NoopMetrics::arc(),
        };
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();

        registry.register_bundle(core_health_component(&state));

        assert_eq!(registry.len(), 4);
        let report = registry
            .run_health(aster_forge_runtime::HealthCheckScope::Diagnostics)
            .await;
        let component_names = report
            .components
            .iter()
            .map(|component| component.name)
            .collect::<Vec<_>>();
        assert_eq!(
            component_names,
            vec!["database", "cache", "audit", "logging"]
        );
        assert_eq!(report.status(), HealthStatus::Healthy);
    }

    #[tokio::test]
    async fn single_readiness_accepts_degraded_memory_fallback() {
        let db = crate::db::connection::open_test_writer(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        let (audit_store, audit_writer) = audit_writer_for().await;
        let audit_health_checkpoint = audit_checkpoint(&audit_writer);
        let state = HealthState {
            audit_store,
            audit_writer,
            logging_health: Arc::new(aster_forge_logging::SinkHealth::default),
            audit_health_checkpoint,
            logging_sink_baseline: logging_baseline(),
            db,
            clock: crate::runtime::clock::system_clock(),
            config: Arc::new(Config::default()),
            cache: redis_on_local_fallback().await,
            metrics: aster_yggdrasil_metrics::NoopMetrics::arc(),
        };

        super::check_ready(&state)
            .await
            .expect("single readiness should accept memory fallback");
    }

    #[tokio::test]
    async fn cluster_readiness_rejects_degraded_memory_fallback() {
        let db = crate::db::connection::open_test_writer(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        let mut config = Config::default();
        config.deployment.profile = crate::config::DeploymentProfile::Cluster;
        let (audit_store, audit_writer) = audit_writer_for().await;
        let audit_health_checkpoint = audit_checkpoint(&audit_writer);
        let state = HealthState {
            audit_store,
            audit_writer,
            logging_health: Arc::new(aster_forge_logging::SinkHealth::default),
            audit_health_checkpoint,
            logging_sink_baseline: logging_baseline(),
            db,
            clock: crate::runtime::clock::system_clock(),
            config: Arc::new(config),
            cache: redis_on_local_fallback().await,
            metrics: aster_yggdrasil_metrics::NoopMetrics::arc(),
        };

        let error = super::check_ready(&state)
            .await
            .expect_err("cluster readiness should reject memory fallback");
        assert_eq!(
            error.api_error_code(),
            crate::api::error_code::AsterErrorCode::RuntimeUnavailable
        );
        assert_eq!(error.retryable(), Some(true));
    }

    #[tokio::test]
    async fn non_zero_logging_sink_counters_degrade_the_diagnostics_report() {
        let db = crate::db::connection::open_test_writer(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        let cache: Arc<dyn CacheBackend> = Arc::new(aster_forge_cache::MemoryCache::new(
            60,
            aster_forge_cache::CacheMetrics::disabled(),
        ));
        let (audit_store, audit_writer) = audit_writer_for().await;
        let audit_health_checkpoint = audit_checkpoint(&audit_writer);
        let state = HealthState {
            audit_store,
            audit_writer,
            logging_health: Arc::new(|| aster_forge_logging::SinkHealth {
                dropped_lines: 2,
                write_errors: 1,
            }),
            audit_health_checkpoint,
            logging_sink_baseline: logging_baseline(),
            db,
            clock: crate::runtime::clock::system_clock(),
            config: Arc::new(Config::default()),
            cache,
            metrics: aster_yggdrasil_metrics::NoopMetrics::arc(),
        };
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(core_health_component(&state));

        let report = registry
            .run_health(aster_forge_runtime::HealthCheckScope::Diagnostics)
            .await;
        let logging = report
            .components
            .iter()
            .find(|component| component.name == "logging")
            .expect("the diagnostics bundle registers the logging component");
        assert_eq!(logging.status, HealthStatus::Degraded);
        assert!(
            logging.message.contains("dropped_lines 2")
                && logging.message.contains("write_errors 1"),
            "the sink counters must be in the message: {}",
            logging.message
        );
        assert_eq!(report.status(), HealthStatus::Degraded);
    }
}
