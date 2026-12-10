//! Shared test fixtures for runtime state construction.
//!
//! Service tests build the full `AppState` through [`setup_state`]/[`setup_state_with_config`]
//! instead of hand-assembling `AppStateParts`, so a new runtime dependency only needs one
//! fixture update.

use std::sync::Arc;

use aster_forge_audit::{AuditLogStore, AuditWriter};
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore, SystemConfigStoreConfig};
use aster_forge_db::DatabaseConfig;
use aster_forge_db::schema::{ForgeReady, ForgeStore};
use aster_forge_mail::testing::MemoryMailSender;
use aster_forge_utils::id::RuntimeId;

use super::state::{AppState, AppStateParts};
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::config::definitions::{CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS};
use crate::config::{Config, PRODUCT_NAMESPACE, RuntimeConfig};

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

/// A migrated test database: the writer connection and the `ForgeReady` proof
/// the Forge stores are connected from.
pub struct TestDatabase {
    /// The migrated writer connection.
    pub db: sea_orm::DatabaseConnection,
    /// Forge's proof that its tables were migrated and verified on `db`.
    pub ready: ForgeReady,
}

/// Builds a fully migrated `AppState` on an in-memory SQLite database.
pub async fn setup_state() -> AppState {
    setup_state_with_config(connect_in_memory().await, Arc::new(Config::default())).await
}

/// The one test `AppState` constructor: builds the state the way startup does, on
/// a migrated database and an explicit config: defaults seeded through the system
/// config store, the runtime config loaded from its rows.
pub async fn setup_state_with_config(database: TestDatabase, config: Arc<Config>) -> AppState {
    let TestDatabase { db, ready } = database;
    let system_config = system_config_store(&ready);
    let db_handles = aster_forge_db::DbHandles::single(db);
    let audit_store = AuditLogStore::connect(&ready, db_handles.clone())
        .expect("the test audit store should connect");
    crate::services::ops::config::ensure_defaults(&system_config)
        .await
        .expect("test defaults should seed");
    let runtime_config = Arc::new(
        RuntimeConfig::load_at_startup(
            system_config
                .list_all()
                .await
                .expect("test settings should list"),
        )
        .expect("the seeded settings should load in test state"),
    );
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

    let state = AppState::from_parts(AppStateParts {
        db_handles,
        config: config.clone(),
        runtime_config,
        cache,
        texture_storage: crate::texture_storage::create_texture_store(&config.texture_storage)
            .expect("test object storage should initialize"),
        mail_sender: MemoryMailSender::default().sender(),
        config_sync: ConfigSyncRuntime::disabled(PRODUCT_NAMESPACE, RuntimeId::generate()),
        metrics: aster_forge_metrics::NoopMetrics::arc(),
        audit_writer: Arc::new(AuditWriter::new(audit_store.clone())),
        audit_store,
        system_config,
        rate_limiter,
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

/// Forge's system config store on a migrated test database, with the product registry, as
/// startup connects it.
pub fn system_config_store(ready: &ForgeReady) -> SystemConfigStore {
    SystemConfigStore::connect(
        ready,
        SystemConfigStoreConfig::new(&CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS),
    )
    .expect("the test system config store should connect")
}

/// Connects an in-memory SQLite database and runs all migrations.
pub async fn connect_in_memory() -> TestDatabase {
    let db = crate::db::connection::open_test_writer(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        pool_size: 1,
        retry_count: 0,
    })
    .await
    .expect("test database should connect");
    let ready =
        aster_yggdrasil_migration::Migrator::run(&db, crate::runtime::clock::system_clock())
            .await
            .expect("test database migration should run");
    TestDatabase { db, ready }
}
