use std::sync::Arc;

use crate::config::Config;
use crate::errors::{AsterError, Result};
use crate::runtime::{AppState, AppStateParts};
use crate::texture_storage;

/// Builds the [`AppState`] shared by every serve role: prepares the runtime
/// temp dir, re-runs config validation at the runtime entry, then wires
/// database handles, runtime config, cache, texture storage, mail, audit,
/// metrics, and config sync into one assembled state.
pub async fn prepare_common_state(config: Arc<Config>) -> Result<AppState> {
    aster_forge_runtime::ensure_runtime_temp_dir(&config.server.temp_dir)
        .await
        .map_err(|error| {
            AsterError::config_error(format!("failed to create runtime temp dir: {error}"))
        })?;

    // Configs built in memory bypass the loader pipeline, so the whole validation (every
    // section, then the cross-section rules) runs again at the runtime entry. A startup
    // failure: the operator reads the full reason, section errors included.
    aster_forge_config::ValidatableConfig::validate(config.as_ref())
        .map_err(|error| AsterError::config_error(error.operator_detail().to_string()))?;
    crate::services::ops::task::validate_task_execution_config()?;

    // One runtime id per process: the config sync instance, the runtime lease owner, the
    // scheduled task claimant and the mail outbox claimant.
    let runtime_id = aster_forge_utils::id::RuntimeId::generate();
    let config_sync = aster_forge_config::build_config_sync_runtime_with_runtime_id(
        &config.config_sync,
        crate::components::PRODUCT_NAMESPACE,
        runtime_id.to_string(),
    )
    // A startup failure (an invalid endpoint, a Redis URL that selects a negative database):
    // refuse to start with the operator's reason.
    .map_err(|error| {
        AsterError::config_error(format!(
            "config sync could not start: {}",
            error.operator_detail()
        ))
    })?;
    let metrics = crate::runtime::metrics::create_metrics_recorder(
        &config.observability,
        config_sync.runtime_id(),
    )?;
    let result = prepare_state(config, &metrics, config_sync, runtime_id).await;
    if result.is_err() {
        // Preserve the startup failure if draining the exporter also fails.
        let _shutdown = crate::runtime::shutdown::shutdown_metrics(&metrics).await;
    }
    result
}

async fn prepare_state(
    config: Arc<Config>,
    metrics: &aster_forge_metrics::SharedMetricsRecorder,
    config_sync: aster_forge_config::ConfigSyncRuntime,
    runtime_id: aster_forge_utils::id::RuntimeId,
) -> Result<AppState> {
    // A missing or weak master key refuses startup before the database opens.
    let signature_sealer =
        crate::config::yggdrasil::signature_key_sealer(config.auth.signature_key_master_key()?);
    let verification_key = config.auth.verification_master_key()?;
    // One time source per process: the Forge stores, the product's own readings, the rate
    // limiter (which reads it under its bucket lock), the login backoff and the JWT signer and
    // verifier share it.
    let time_source: Arc<dyn aster_forge_utils::time::TimeSource> =
        Arc::new(aster_forge_utils::time::SystemClock);
    let clock = crate::runtime::clock::Clock::new(time_source.clone());
    let database = config.database_config()?;
    // The cache and the rate limiter start before the database migrations: their refusals (a
    // cache configuration error, an evicting Redis) then stop startup before any irreversible
    // migration runs.
    let cache = create_runtime_cache(config.as_ref()).await?;
    // One limiter for every rate limit tier. On Redis it checks the server once and refuses to
    // start when the deployment-wide limits cannot hold.
    let rate_limiter = aster_forge_cache::GcraLimiter::new(
        cache.clone(),
        config.rate_limit.redis_eviction,
        time_source.clone(),
    )
    .await
    .map_err(|error| AsterError::config_error(format!("rate limiter could not start: {error}")))?;
    let prepared = crate::db::runtime::prepare_database_handles(
        &database,
        metrics,
        clock.clone(),
        runtime_id.clone(),
        &verification_key,
    )
    .await?;
    let (db_handles, forge_stores) = (prepared.handles, prepared.stores);

    crate::services::ops::config::bootstrap_insecure_cookies(
        &forge_stores.system_config,
        config.auth.bootstrap_insecure_cookies,
    )
    .await?;
    crate::services::ops::config::ensure_defaults(&forge_stores.system_config).await?;
    // Before the first snapshot: a plaintext key from an earlier release is
    // sealed here, so the runtime config never holds it in the clear.
    crate::services::yggdrasil::signature::ensure_signature_key(
        db_handles.writer(),
        &forge_stores.system_config,
        &signature_sealer,
    )
    .await?;
    let runtime_config = crate::config::runtime::prepare_runtime_config(
        &forge_stores.system_config,
        &config.auth,
        crate::services::auth::credentials::login_backoff(
            &config.rate_limit,
            cache.clone(),
            time_source.clone(),
        ),
        time_source,
    )
    .await?;
    crate::services::yggdrasil::session_forward::ensure_builtin_servers(
        db_handles.writer(),
        crate::runtime::clock::unlocked_write_time(&clock)?,
    )
    .await?;
    let texture_storage = texture_storage::create_texture_store(&config.texture_storage)?;

    let audit_writer = std::sync::Arc::new(aster_forge_audit::AuditWriter::new(
        forge_stores.audit_logs.clone(),
    ));
    let mail_sender = crate::services::mail::sender::runtime_sender(runtime_config.clone());
    AppState::from_parts(AppStateParts {
        db_handles,
        forge_stores,
        clock,
        config,
        runtime_config,
        cache,
        texture_storage,
        mail_sender,
        config_sync,
        metrics: metrics.clone(),
        audit_writer,
        rate_limiter,
    })
}

async fn create_runtime_cache(
    config: &Config,
) -> Result<std::sync::Arc<dyn aster_forge_cache::CacheBackend>> {
    // A cluster needs the shared cache, so an unavailable Redis refuses startup; a single
    // instance may start on a memory cache while Redis is unreachable. A configuration error
    // (bad URL, missing TLS, refused auth) refuses startup in either profile.
    let failure_policy = if config.deployment.requires_shared_runtime() {
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError
    } else {
        aster_forge_cache::CacheBackendFailurePolicy::FallbackToMemory
    };

    aster_forge_cache::create_cache(
        &config.cache,
        failure_policy,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .map_err(|error| {
        AsterError::config_error(format!(
            "configured cache backend could not be created: {error}"
        ))
    })
}

#[cfg(test)]
mod observability_startup_tests {
    use super::prepare_common_state;
    use crate::config::Config;
    use std::{path::PathBuf, sync::Arc};

    struct TestRuntimeRoot(PathBuf);

    impl TestRuntimeRoot {
        fn create() -> Self {
            let root = std::env::temp_dir().join(format!(
                "aster-yggdrasil-runtime-test-{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&root).expect("temporary runtime root should be created");
            Self(root)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestRuntimeRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn isolated_config(root: &std::path::Path) -> Config {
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

        let state = prepare_common_state(Arc::new(config))
            .await
            .expect("runtime state should prepare with an isolated SQLite database");

        #[cfg(feature = "metrics")]
        assert!(
            state
                .metrics()
                .provider()
                .is_some_and(|provider| provider.enabled())
        );
        #[cfg(not(feature = "metrics"))]
        assert!(state.metrics().provider().is_none());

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

        let error = match prepare_common_state(Arc::new(config)).await {
            Ok(_) => panic!("section validation should reject the oversized shutdown budget"),
            Err(error) => error,
        };
        assert!(error.message().contains("24 hours"), "{error}");
    }

    /// A weak signature master key refuses startup with an actionable error
    /// naming the setting, never the key, before the database is opened.
    #[tokio::test]
    async fn a_weak_signature_master_key_refuses_startup_before_the_database_opens() {
        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.auth.signature_key_secret_key =
            secrecy::SecretString::from("too-short-master-key".to_owned());

        let error = match prepare_common_state(Arc::new(config)).await {
            Ok(_) => panic!("a weak signature master key must refuse startup"),
            Err(error) => error,
        };
        assert!(
            error.message().contains("auth.signature_key_secret_key"),
            "{error}"
        );
        assert!(error.message().contains("at least 32"), "{error}");
        assert!(!error.message().contains("too-short-master-key"), "{error}");
        assert!(
            !root.path().join("aster_yggdrasil.db").exists(),
            "the database must not be created"
        );
    }

    /// The cross-section pass also runs at the entry: a cluster profile over
    /// local-only dependencies fails before assembly.
    #[tokio::test]
    async fn in_memory_config_with_cluster_conflict_fails_before_assembly() {
        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.deployment.profile = crate::config::DeploymentProfile::Cluster;

        let error = match prepare_common_state(Arc::new(config)).await {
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

    /// A cache refusal stops startup before the database is opened, so an upgrade refused for
    /// its cache settings has not run any irreversible migration.
    #[tokio::test]
    async fn a_cache_refusal_stops_startup_before_the_database_is_opened() {
        let root = TestRuntimeRoot::create();
        let mut config = isolated_config(root.path());
        config.cache.backend = "redis".to_string();
        // Passes section validation; only building the client refuses it.
        config.cache.endpoint = "not a redis url".into();

        let error = match prepare_common_state(Arc::new(config)).await {
            Ok(_) => panic!("a malformed Redis URL must refuse startup"),
            Err(error) => error,
        };
        assert!(
            error
                .message()
                .contains("configured cache backend could not be created"),
            "{error}"
        );
        assert!(
            !root.path().join("aster_yggdrasil.db").exists(),
            "the SQLite database must not have been created, let alone migrated"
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

        let error = match prepare_common_state(Arc::new(config)).await {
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

    #[tokio::test]
    async fn single_profile_falls_back_to_memory_when_redis_is_unavailable() {
        let cache = create_runtime_cache(&redis_config(DeploymentProfile::Single))
            .await
            .expect("single profile should fall back to memory cache");

        assert_eq!(cache.backend_name(), "memory");
    }

    #[tokio::test]
    async fn single_profile_refuses_a_malformed_redis_url() {
        let mut config = redis_config(DeploymentProfile::Single);
        config.cache.endpoint = "not a redis url".into();
        let error = match create_runtime_cache(&config).await {
            Ok(cache) => panic!(
                "a configuration error must not fall back to {}",
                cache.backend_name()
            ),
            Err(error) => error,
        };

        assert!(
            error.message().contains("cache backend"),
            "{}",
            error.message()
        );
    }

    /// Forge's Redis clients (cache, config sync) build with rustls by default: a `rediss://`
    /// endpoint gets a client instead of being refused as needing TLS this build lacks.
    #[tokio::test]
    async fn rediss_endpoints_get_past_the_tls_check() {
        let mut config = redis_config(DeploymentProfile::Cluster);
        config.cache.endpoint = "rediss://127.0.0.1:1/0".into();
        let error = aster_forge_cache::create_cache(
            &config.cache,
            aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
            aster_forge_cache::CacheMetrics::disabled(),
        )
        .await
        .err()
        .expect("nothing listens on port 1");
        // Unreachable, not refused as needing TLS this build lacks (a configuration error).
        assert!(error.is_unavailable(), "{error}");
    }

    #[tokio::test]
    async fn cluster_profile_returns_error_when_redis_is_unavailable() {
        let error = match create_runtime_cache(&redis_config(DeploymentProfile::Cluster)).await {
            Ok(_) => panic!("cluster profile should require redis cache"),
            Err(error) => error,
        };

        assert!(error.message().contains("cache backend"));
    }
}
