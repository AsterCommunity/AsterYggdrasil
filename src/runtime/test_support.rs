//! Shared test fixtures for runtime state construction.
//!
//! Service tests build the full `AppState` through [`setup_state`]/[`setup_state_from_db`]
//! instead of hand-assembling `AppStateParts`, so a new runtime dependency only needs one
//! fixture update.

use std::sync::Arc;

use aster_forge_audit::AuditWriter;

use super::accounts::{AccountKernel, AccountKernelInputs, registration_window};
use super::state::{AppState, AppStateParts};
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::config::{Config, RuntimeConfig};
use aster_forge_db::DatabaseConfig;

/// A GCRA limiter on its own memory cache, as startup builds one on the
/// configured cache.
pub async fn memory_rate_limiter() -> aster_forge_cache::GcraLimiter {
    let cache = aster_forge_cache::create_cache(
        &aster_forge_cache::CacheConfig::default(),
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("the test memory cache should build");
    crate::api::middleware::rate_limit::start_rate_limiter(
        cache,
        &Config::default().rate_limit,
        Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("a memory rate limiter should start")
}

/// The per-IP limiter set built from the default config on its own memory
/// limiter, for unit tests that register routes without an `AppState`.
pub async fn default_ip_rate_limits() -> IpRateLimits {
    let config = Config::default();
    IpRateLimits::new(
        &memory_rate_limiter().await,
        &config.rate_limit,
        &config.network_trust.trusted_proxies,
        &aster_forge_middleware::rate_limit::RateLimitMetrics::disabled(),
    )
}

/// Builds a fully migrated `AppState` on an in-memory SQLite database.
pub async fn setup_state() -> AppState {
    let db = connect_in_memory().await;
    setup_state_from_db(db).await
}

/// Builds an `AppState` from an already-connected database. Migrations are the
/// caller's responsibility; they have usually just run on this connection.
pub async fn setup_state_from_db(db: sea_orm::DatabaseConnection) -> AppState {
    setup_state_with_config(db, Arc::new(Config::default())).await
}

/// Builds an `AppState` from an already-connected database and an explicit config.
/// Used by tests that need a customized `Config` (e.g. a temp local storage root).
pub async fn setup_state_with_config(
    db: sea_orm::DatabaseConnection,
    config: Arc<Config>,
) -> AppState {
    let runtime_config = Arc::new(RuntimeConfig::new());
    runtime_config
        .reload(&db)
        .await
        .expect("runtime config should load in test state");
    let cache = aster_forge_cache::create_cache(
        &config.cache,
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("the test cache should build");
    let rate_limiter = crate::api::middleware::rate_limit::start_rate_limiter(
        Arc::clone(&cache),
        &config.rate_limit,
        Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("the test rate limiter should start");
    let accounts = account_kernel(&db, &config, &runtime_config, Arc::clone(&cache)).await;

    let state = AppState::from_parts(AppStateParts {
        db_handles: aster_forge_db::DbHandles::single(db.clone()),
        config: config.clone(),
        runtime_config,
        cache,
        texture_storage: crate::texture_storage::create_texture_store(&config.texture_storage)
            .expect("test object storage should initialize"),
        mail_sender: aster_forge_mail::memory_sender(),
        config_sync: aster_forge_config::system::ConfigSyncRuntime::disabled_for_test(
            "aster_yggdrasil",
        ),
        metrics: aster_forge_metrics::NoopMetrics::arc(),
        audit_writer: Arc::new(AuditWriter::new(db)),
        rate_limiter,
        accounts,
    })
    .expect("test AppState should build");

    // Integration-style fixtures never run the runtime component bundle, so the
    // writer is started here; the component path in these test processes never
    // reaches its own start phase.
    state
        .audit_writer()
        .start()
        .await
        .expect("test audit writer should start");

    state
}

/// The fixed master key tests seal the providers' client secrets with.
pub fn client_secret_keys() -> aster_yggdrasil_migration::provider_secrets::ClientSecretKeys {
    aster_yggdrasil_migration::provider_secrets::ClientSecretKeys::new(
        aster_forge_crypto::MasterKey::new(TEST_MASTER_KEY).expect("the test master key is valid"),
    )
}

/// The master key of every test configuration and database.
pub const TEST_MASTER_KEY: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Forge's account kernel on a migrated test database, as startup connects it. Running the
/// migrations again finds nothing to apply and gives the verified `ForgeReady`.
pub async fn account_kernel(
    db: &sea_orm::DatabaseConnection,
    config: &Config,
    runtime_config: &RuntimeConfig,
    cache: Arc<dyn aster_forge_cache::CacheBackend>,
) -> AccountKernel {
    let ready = aster_yggdrasil_migration::Migrator::run(
        db,
        crate::runtime::clock::system_clock(),
        &client_secret_keys(),
    )
    .await
    .expect("the migrated test database should verify");
    AccountKernel::connect(
        &ready,
        AccountKernelInputs {
            auth: &config.auth,
            registration_window: registration_window(runtime_config)
                .expect("the default activation lifetime is a registration window"),
            rate_limit_enabled: config.rate_limit.enabled,
            cache,
            time_source: Arc::new(aster_forge_utils::time::SystemClock),
        },
    )
    .await
    .expect("the account kernel should connect in test state")
}

/// Connects an in-memory SQLite database and runs all migrations.
pub async fn connect_in_memory() -> sea_orm::DatabaseConnection {
    let db = crate::db::connection::open_test_writer(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        pool_size: 1,
        retry_count: 0,
    })
    .await
    .expect("test database should connect");
    aster_yggdrasil_migration::Migrator::run(
        &db,
        crate::runtime::clock::system_clock(),
        &crate::runtime::test_support::client_secret_keys(),
    )
    .await
    .expect("test database migration should run");
    db
}
