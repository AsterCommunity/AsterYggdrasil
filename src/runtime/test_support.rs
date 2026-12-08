//! Shared test fixtures for runtime state construction.
//!
//! Service tests build the full `AppState` through [`setup_state`]/[`setup_state_from_db`]
//! instead of hand-assembling `AppStateParts`, so a new runtime dependency only needs one
//! fixture update.

use aster_forge_db::ExecuteSql;
use std::sync::Arc;

use aster_forge_audit::AuditWriter;
use aster_forge_utils::id::RuntimeId;
use sea_orm::DatabaseConnection;

use super::state::{AppState, AppStateParts};
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::config::{Config, RuntimeConfig};
use crate::db::ForgeStores;

/// An in-memory SQLite database with every Forge and product migration applied, and the
/// Forge stores built on it.
pub struct TestDatabase {
    /// The single-connection writer.
    pub db: DatabaseConnection,
    /// The Forge-owned stores over `db`.
    pub stores: ForgeStores,
}

/// The process's GCRA limiter over a fresh memory cache, for tests that build rate limit
/// tiers without an `AppState`.
pub async fn memory_rate_limiter() -> aster_forge_cache::GcraLimiter {
    let cache = aster_forge_cache::create_cache(
        &aster_forge_cache::CacheConfig::default(),
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    aster_forge_cache::GcraLimiter::new(
        cache,
        aster_forge_cache::RedisEvictionPolicy::default(),
        Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("memory GCRA limiter should start")
}

/// The per-IP limiter set built from the default config, for unit tests that
/// register routes without an `AppState`.
pub async fn default_ip_rate_limits() -> IpRateLimits {
    let config = Config::default();
    IpRateLimits::from_config(
        &config.rate_limit,
        &config.network_trust.trusted_proxies,
        &memory_rate_limiter().await,
    )
    .expect("default rate limit tiers should build")
}

/// Builds a fully migrated `AppState` on an in-memory SQLite database.
pub async fn setup_state() -> AppState {
    setup_state_from_db(memory_database().await).await
}

/// Builds an `AppState` from an already-migrated database.
pub async fn setup_state_from_db(database: TestDatabase) -> AppState {
    setup_state_with_config(database, Arc::new(Config::default())).await
}

/// Builds an `AppState` from an already-migrated database and an explicit config.
/// Used by tests that need a customized `Config` (e.g. a temp local storage root).
pub async fn setup_state_with_config(database: TestDatabase, config: Arc<Config>) -> AppState {
    let TestDatabase { db, stores } = database;
    // One time source for the state's clock, the JWT runtimes, the login backoff and the rate
    // limiter.
    let time_source: Arc<dyn aster_forge_utils::time::TimeSource> =
        Arc::new(aster_forge_utils::time::SystemClock);
    let cache = aster_forge_cache::create_cache(
        &config.cache,
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    let runtime_config = Arc::new(RuntimeConfig::new());
    runtime_config
        .load_at_startup(&stores.system_config)
        .await
        .expect("runtime config should load in test state");
    runtime_config
        .install_auth_runtimes(
            crate::config::TEST_JWT_SECRET,
            config.auth.password_hash_max_concurrency,
            crate::services::auth::credentials::login_backoff(
                &config.rate_limit,
                cache.clone(),
                time_source.clone(),
            ),
            config
                .auth
                .signature_key_master_key()
                .expect("test config should carry a valid signature master key"),
            time_source.clone(),
        )
        .await
        .expect("auth runtimes should install in test state");
    let rate_limiter = aster_forge_cache::GcraLimiter::new(
        cache.clone(),
        aster_forge_cache::RedisEvictionPolicy::default(),
        time_source.clone(),
    )
    .await
    .expect("test GCRA limiter should start");
    let audit_writer = Arc::new(AuditWriter::new(stores.audit_logs.clone()));

    let state = AppState::from_parts(AppStateParts {
        db_handles: aster_forge_db::DbHandles::single(db),
        forge_stores: stores,
        clock: crate::runtime::clock::Clock::new(time_source),
        config: config.clone(),
        runtime_config,
        cache,
        texture_storage: crate::texture_storage::create_texture_store(&config.texture_storage)
            .expect("test object storage should initialize"),
        mail_sender: aster_forge_mail::memory_sender(),
        config_sync: aster_forge_config::ConfigSyncRuntime::disabled_for_test(
            crate::components::PRODUCT_NAMESPACE,
        ),
        metrics: aster_forge_metrics::NoopMetrics::arc(),
        audit_writer,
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

/// The fixed verification master key of test states.
pub fn test_verification_key() -> aster_forge_crypto::MasterKey {
    aster_forge_crypto::MasterKey::new(crate::config::TEST_VERIFICATION_SECRET_KEY)
        .expect("the test verification master key should be valid")
}

/// The system wall clock for test fixtures (seeded rows, request bodies, a `ManualClock`'s start):
/// a reading no lock precedes, through the same `Clock` handle production reads, since the
/// clippy contract refuses reading a `TimeSource` directly.
pub fn wall_now() -> chrono::DateTime<chrono::Utc> {
    crate::runtime::clock::Clock::new(Arc::new(aster_forge_utils::time::SystemClock))
        .now_unlocked(crate::runtime::clock::WaitBound::NoLock)
        .expect("the system clock should read a storable time")
}

/// Connects an in-memory SQLite database, runs every migration and builds the Forge stores.
pub async fn memory_database() -> TestDatabase {
    memory_database_with_clock(Arc::new(aster_forge_utils::time::SystemClock)).await
}

/// [`memory_database`] whose stores read `clock`: the audit and mail stores date their rows
/// from it, so a test seeds rows at chosen times by setting a `ManualClock` before each write.
pub async fn memory_database_with_clock(
    clock: Arc<dyn aster_forge_utils::time::TimeSource>,
) -> TestDatabase {
    let handles = crate::db::open_database(
        &aster_forge_db::DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        },
        &aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .expect("test database should connect");
    let db = handles.writer().clone();
    let ready =
        aster_yggdrasil_migration::Migrator::run(&db, crate::runtime::clock::Clock::new(clock))
            .await
            .expect("test database migration should run");
    let stores = ForgeStores::connect(&ready, RuntimeId::generate(), &test_verification_key())
        .expect("Forge stores should build");
    TestDatabase { db, stores }
}

/// An audit store whose table is gone: every write fails, so a writer over it keeps its
/// records unconfirmed.
pub async fn broken_audit_store() -> aster_forge_audit::AuditLogStore {
    let database = memory_database().await;
    database
        .db
        .execute_sql("DROP TABLE aster_forge_audit_logs")
        .await
        .expect("dropping the audit table should succeed");
    database.stores.audit_logs
}

/// A fresh idempotency key for one audit row written by a test.
pub fn audit_key() -> aster_forge_utils::idempotency_key::IdempotencyKey {
    aster_forge_utils::idempotency_key::IdempotencyKey::parse(&format!(
        "test:{}",
        uuid::Uuid::new_v4()
    ))
    .expect("a UUID key is valid")
}

/// Writes one audit row atomically through Forge's store, as a fixture.
pub async fn insert_audit_row(
    state: &AppState,
    request: aster_forge_audit::AuditLogCreate,
) -> aster_forge_audit::AuditLogEntry {
    let store = &state.forge_stores.audit_logs;
    aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        store.create_in(txn, request).await
    })
    .await
    .expect("test audit row should insert")
    .into_entry()
}
