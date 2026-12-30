use std::sync::Arc;

use crate::config::definitions::{CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS};
use crate::config::{Config, RuntimeConfig};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::{AccountKernel, AccountKernelInputs, FlowWorker};
use crate::runtime::{AppState, AppStateParts, LoggingHealth};
use crate::services::mail::outbox::{OutboxMailHandler, OutboxMailHandlerParts, mail_outbox};
use crate::texture_storage;
use aster_forge_audit::AuditLogStore;
use aster_forge_config::system::{SystemConfigStore, SystemConfigStoreConfig};
use aster_forge_db::schema::ForgeStore;
use aster_forge_mail::MailOutboxStore;
use aster_forge_tasks::{TaskQueue, TaskStore};

/// The state every serve role shares, and the account flows' worker, which the role's
/// components run.
pub struct PreparedState {
    /// The assembled state.
    pub state: AppState,
    /// The account flows' worker ([`crate::runtime::accounts::flow_worker_component`]).
    pub flow_worker: FlowWorker,
}

/// Builds the [`AppState`] shared by every serve role: prepares the runtime
/// temp dir, re-runs config validation at the runtime entry, then wires
/// database handles, runtime config, cache, texture storage, mail, audit,
/// metrics, and config sync into one assembled state.
pub async fn prepare_common_state(
    config: Arc<Config>,
    logging_health: LoggingHealth,
    role: crate::runtime::role::ServeRole,
) -> Result<PreparedState> {
    aster_forge_runtime::ensure_runtime_temp_dir(&config.server.temp_dir)
        .await
        .map_err(|error| {
            AsterError::config_error(format!("failed to create runtime temp dir: {error}"))
        })?;

    // Configs built in memory bypass the loader pipeline, so the loader's
    // exact sequence — section validation, then the root cross-section pass —
    // runs again at the runtime entry.
    aster_forge_config::ValidatableConfig::validate(config.as_ref())?;

    // The mail template registry is process-constant data, so an inconsistency
    // is a build defect: refuse startup instead of failing per mail later.
    crate::services::mail::template::validate_template_registry().map_err(|error| {
        AsterError::config_error(format!(
            "the mail template registry is inconsistent: {error}"
        ))
    })?;

    let config_sync = aster_forge_config::system::build_config_sync_runtime(
        &config.config_sync,
        crate::config::PRODUCT_NAMESPACE,
        aster_forge_utils::id::RuntimeId::generate(),
    )?;
    let metrics = crate::runtime::metrics::create_metrics_recorder(
        &config.observability,
        &config_sync.runtime_id().to_string(),
        role.as_str(),
    )?;
    let result = prepare_state(config, &metrics, config_sync, logging_health).await;
    if result.is_err() {
        // Preserve the startup failure if draining the exporter also fails.
        let _shutdown = crate::runtime::shutdown::shutdown_metrics(&metrics).await;
    }
    result
}

async fn prepare_state(
    config: Arc<Config>,
    metrics: &aster_yggdrasil_metrics::SharedMetricsRecorder,
    config_sync: aster_forge_config::system::ConfigSyncRuntime,
    logging_health: LoggingHealth,
) -> Result<PreparedState> {
    let clock = aster_forge_db::clock::Clock::new(Arc::new(aster_forge_utils::time::SystemClock));
    let database = crate::db::runtime::prepare_database(
        &config.database_config()?,
        metrics,
        clock.clone(),
        &config.secrets.keys(),
    )
    .await?;
    let system_config = SystemConfigStore::connect(
        &database.ready,
        SystemConfigStoreConfig::new(&CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS),
    )?;
    let audit_store = AuditLogStore::connect(&database.ready, database.handles.clone())?;
    // The process's runtime id: config sync's, recorded by every outbox claim.
    let mail_outbox_store =
        MailOutboxStore::connect(&database.ready, config_sync.runtime_id().clone())?;
    let task_queue = TaskQueue::new(
        TaskStore::connect(&database.ready, config_sync.runtime_id().clone())?,
        crate::config::PRODUCT_NAMESPACE,
    );
    let db_handles = database.handles;

    crate::services::ops::config::ensure_defaults(&system_config).await?;
    // The startup repairs run before the runtime config loads, so the process reads the
    // repaired values.
    crate::services::ops::config::rewrite_template_branding_description(
        &system_config,
        db_handles.writer(),
    )
    .await?;
    crate::services::auth::external::ensure_microsoft_tenant_options(db_handles.writer()).await?;
    // The signature key is written before the runtime config loads, so the cache starts with it.
    crate::services::yggdrasil::signature::ensure_signature_key(
        &system_config,
        db_handles.writer(),
        &config.secrets.keys(),
    )
    .await?;
    let runtime_config = Arc::new(RuntimeConfig::load_at_startup(
        system_config.list_all().await?,
    )?);
    // A sealed SMTP password the master key does not open refuses startup, naming
    // `secrets.master_key` (the signing key was checked above); the opened settings are dropped.
    runtime_config
        .mail_settings()
        .open(&config.secrets.keys())
        .map_err(|error| AsterError::config_error(error.to_string()))?;
    crate::services::yggdrasil::session_forward::ensure_builtin_servers(
        db_handles.writer(),
        // No lock: it stamps a new row no other transaction holds.
        clock.now_unlocked(aster_forge_db::clock::WaitBound::NoLock)?,
    )
    .await?;
    crate::services::user::group::ensure_default_group(
        db_handles.writer(),
        // No lock: it stamps a new row no other transaction holds.
        clock.now_unlocked(aster_forge_db::clock::WaitBound::NoLock)?,
    )
    .await?;
    let cache = create_runtime_cache(config.as_ref(), metrics).await?;
    let rate_limiter = crate::api::middleware::rate_limit::start_rate_limiter(
        Arc::clone(&cache),
        &config.rate_limit,
        clock.time_source(),
    )
    .await?;
    let texture_storage = texture_storage::create_texture_store(&config.texture_storage, metrics)?;

    let audit_writer = Arc::new(aster_forge_audit::AuditWriter::new(audit_store.clone()));
    let mail_sender = crate::services::mail::sender::runtime_sender(
        runtime_config.clone(),
        config.secrets.keys(),
    );
    let mail_outbox = mail_outbox(
        mail_outbox_store.clone(),
        OutboxMailHandler::new(OutboxMailHandlerParts {
            runtime_config: Arc::clone(&runtime_config),
            system_config: system_config.clone(),
            mail_sender: Arc::clone(&mail_sender),
            audit_writer: Arc::clone(&audit_writer),
            audit_store: audit_store.clone(),
            metrics: metrics.clone(),
        }),
    );
    let (accounts, flow_worker) = AccountKernel::connect(
        &database.ready,
        AccountKernelInputs {
            auth: &config.auth,
            master_key: &config.secrets.master_key,
            runtime_config: &runtime_config,
            runtime_id: config_sync.runtime_id().clone(),
            audit_store: &audit_store,
            mail_wakeup: mail_outbox.wakeup().clone(),
            rate_limit: &config.rate_limit,
            cache: Arc::clone(&cache),
            rate_limiter: rate_limiter.clone(),
            tasks: task_queue.clone(),
            purge_effects: crate::services::commit_effects::EffectHandles::new(
                Arc::clone(&cache),
                db_handles.writer().clone(),
                clock.clone(),
                Arc::clone(&texture_storage),
            ),
            time_source: clock.time_source(),
        },
    )
    .await?;
    let state = AppState::from_parts(AppStateParts {
        db_handles,
        config,
        runtime_config,
        cache,
        texture_storage,
        mail_sender,
        config_sync,
        metrics: metrics.clone(),
        audit_writer,
        audit_store,
        system_config,
        mail_outbox_store,
        clock,
        runtime_lease_store: aster_forge_runtime::RuntimeLeaseDbStore::connect(
            &database.ready,
            (),
        )?,
        scheduled_task_store: aster_forge_tasks::ScheduledTaskDbStore::connect(
            &database.ready,
            (),
        )?,
        mail_outbox,
        task_queue,
        rate_limiter,
        accounts,
        logging_health,
    })?;
    Ok(PreparedState { state, flow_worker })
}

async fn create_runtime_cache(
    config: &Config,
    metrics: &aster_yggdrasil_metrics::SharedMetricsRecorder,
) -> Result<std::sync::Arc<dyn aster_forge_cache::CacheBackend>> {
    let failure_policy = if config.deployment.requires_shared_runtime() {
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError
    } else {
        aster_forge_cache::CacheBackendFailurePolicy::FallbackToMemory
    };

    let cache_metrics = match metrics.forge_recorder().provider() {
        Some(provider) => aster_forge_cache::CacheMetrics::new(std::sync::Arc::new(
            aster_forge_metrics::CacheClientMetrics::new(&provider)
                .map_err(|error| AsterError::config_error(error.to_string()))?,
        )),
        None => aster_forge_cache::CacheMetrics::disabled(),
    };
    aster_forge_cache::create_cache(&config.cache, failure_policy, cache_metrics)
        .await
        .map_err(|error| {
            AsterError::config_error(format!(
                "configured cache backend could not be created: {error}"
            ))
        })
}

#[cfg(test)]
mod upgrade_startup_tests;

#[cfg(test)]
mod observability_startup_tests {
    use super::prepare_common_state;
    use crate::config::Config;
    use std::{path::PathBuf, sync::Arc};

    pub(super) struct TestRuntimeRoot(PathBuf);

    impl TestRuntimeRoot {
        pub(super) fn create() -> Self {
            let root = std::env::temp_dir().join(format!(
                "aster-yggdrasil-runtime-test-{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&root).expect("temporary runtime root should be created");
            Self(root)
        }

        pub(super) fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestRuntimeRoot {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    pub(super) fn default_logging_health() -> crate::runtime::LoggingHealth {
        Arc::new(aster_forge_logging::SinkHealth::default)
    }

    pub(super) fn isolated_config(root: &std::path::Path) -> Config {
        let mut config = Config::default();
        config.database.url = Some(
            format!(
                "sqlite://{}?mode=rwc",
                root.join("aster_yggdrasil.db").display()
            )
            .into(),
        );
        config.database.retry_count = 0;
        config.server.temp_dir = root.join("temp").display().to_string();
        config.texture_storage.local_root = root.join("textures").display().to_string();
        config
    }

    #[tokio::test]
    async fn prepared_state_keeps_the_configured_metrics_recorder() {
        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.observability.prometheus.enabled = cfg!(feature = "metrics");

        let state = prepare_common_state(
            Arc::new(config),
            default_logging_health(),
            crate::runtime::role::ServeRole::All,
        )
        .await
        .expect("runtime state should prepare with an isolated SQLite database")
        .state;

        #[cfg(feature = "metrics")]
        assert!(
            state
                .metrics()
                .forge_recorder()
                .provider()
                .is_some_and(|provider| provider.enabled())
        );
        #[cfg(not(feature = "metrics"))]
        assert!(state.metrics().forge_recorder().provider().is_none());

        crate::runtime::shutdown::shutdown_metrics(state.metrics())
            .await
            .expect("configured metrics provider should shut down");
    }

    /// Configs built in memory bypass the loader, so the entry re-runs the
    /// section pass: an oversized shutdown budget fails before any runtime
    /// component is assembled.
    #[tokio::test]
    async fn in_memory_config_with_invalid_worker_budget_fails_before_assembly() {
        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.worker.drain_timeout_secs = 86_400;
        config.worker.cancellation_timeout_secs = 1;

        let error = match prepare_common_state(
            Arc::new(config),
            default_logging_health(),
            crate::runtime::role::ServeRole::All,
        )
        .await
        {
            Ok(_) => panic!("section validation should reject the oversized shutdown budget"),
            Err(error) => error,
        };
        assert!(error.message().contains("24 hours"), "{error}");
    }

    /// The cross-section pass also runs at the entry: a cluster profile over
    /// local-only dependencies fails before assembly.
    #[tokio::test]
    async fn in_memory_config_with_cluster_conflict_fails_before_assembly() {
        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.deployment.profile = crate::config::DeploymentProfile::Cluster;

        let error = match prepare_common_state(
            Arc::new(config),
            default_logging_health(),
            crate::runtime::role::ServeRole::All,
        )
        .await
        {
            Ok(_) => {
                panic!(
                    "cross-section validation should reject a cluster profile with local dependencies"
                )
            }
            Err(error) => error,
        };
        assert!(
            error.message().contains("invalid deployment profile"),
            "{error}"
        );
    }

    #[cfg(feature = "otlp-metrics")]
    #[actix_web::test]
    async fn startup_failure_shuts_down_the_configured_otlp_exporter() {
        use actix_web::{App, HttpResponse, HttpServer, web};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1/metrics", listener.local_addr().unwrap());
        let (send, mut received) = tokio::sync::mpsc::unbounded_channel();
        let server = HttpServer::new(move || {
            let send = send.clone();
            App::new().route(
                "/v1/metrics",
                web::post().to(move |_body: web::Bytes| {
                    let send = send.clone();
                    async move {
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "the collector side is awaited by the test; the send is its one signal"
                        )]
                        let _ = send.send(());
                        HttpResponse::Ok().finish()
                    }
                }),
            )
        })
        .workers(1)
        .disable_signals()
        .listen(listener)
        .unwrap()
        .run();
        let handle = server.handle();
        let task = actix_web::rt::spawn(server);

        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.database.url = Some(
            format!(
                "sqlite://{}/missing/aster_yggdrasil.db?mode=rwc",
                root.path().display()
            )
            .into(),
        );
        config.observability.otlp_metrics.enabled = true;
        config.observability.otlp_metrics.endpoint = endpoint;
        config.observability.otlp_metrics.interval_seconds = 300;

        let error = match prepare_common_state(
            Arc::new(config),
            default_logging_health(),
            crate::runtime::role::ServeRole::All,
        )
        .await
        {
            Ok(_) => panic!("database connection should fail for a missing parent directory"),
            Err(error) => error,
        };
        assert!(error.message().contains("database"));
        tokio::time::timeout(std::time::Duration::from_secs(3), received.recv())
            .await
            .expect("startup failure should drain and shut down the OTLP exporter")
            .expect("the local collector should receive the final export");

        handle.stop(true).await;
        task.await.unwrap().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::create_runtime_cache;
    use crate::config::{Config, DeploymentProfile};

    fn redis_config(profile: DeploymentProfile) -> Config {
        let mut config = Config::default();
        config.deployment.profile = profile;
        config.cache.backend = "redis".to_string();
        config.cache.endpoint = "redis://127.0.0.1:1/0".into();
        config
    }

    /// A single instance starts with Redis down: the Redis cache serves from its local fallback
    /// and reconnects by itself when Redis answers (Forge's `FallbackToMemory`), so the backend
    /// stays the Redis one instead of being swapped for a memory cache until restart.
    #[tokio::test]
    async fn single_profile_starts_on_the_redis_fallback_when_redis_is_unavailable() {
        let cache = create_runtime_cache(
            &redis_config(DeploymentProfile::Single),
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
        )
        .await
        .expect("single profile should start on the local fallback");

        assert_eq!(cache.backend_name(), "redis");
    }

    #[tokio::test]
    async fn cluster_profile_returns_error_when_redis_is_unavailable() {
        let error = match create_runtime_cache(
            &redis_config(DeploymentProfile::Cluster),
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
        )
        .await
        {
            Ok(_) => panic!("cluster profile should require redis cache"),
            Err(error) => error,
        };

        assert!(error.message().contains("cache backend"));
    }
}
