//! Shared test fixtures for runtime state construction.
//!
//! Service tests build the full `AppState` through [`setup_state`]/[`setup_state_with_config`]
//! instead of hand-assembling `AppStateParts`, so a new runtime dependency only needs one
//! fixture update.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "Test-only code: fixture sizes and counters are literal constants far below any bound."
)]

use std::sync::Arc;

use aster_forge_audit::{AuditLogStore, AuditWriter};
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore, SystemConfigStoreConfig};
use aster_forge_db::DatabaseConfig;
use aster_forge_db::schema::{ForgeReady, ForgeStore};
use aster_forge_mail::MailOutboxStore;
use aster_forge_mail::testing::MemoryMailSender;
use aster_forge_utils::id::RuntimeId;

use super::accounts::{AccountKernel, AccountKernelInputs, FlowWorker};
use super::state::{AppState, AppStateParts};
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::config::definitions::{CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS};
use crate::config::{Config, PRODUCT_NAMESPACE, RuntimeConfig};
use crate::runtime::AccountRuntimeState as _;
use crate::services::mail::outbox::{OutboxMailHandler, OutboxMailHandlerParts, mail_outbox};
use crate::services::user::account::AccountUser;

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
        &aster_forge_middleware::rate_limit::RateLimitMetrics::disabled(),
    )
    .expect("the default config's distinct tier ids cannot collide")
}

/// A migrated test database: the writer connection and the `ForgeReady` proof
/// the Forge stores are connected from.
pub struct TestDatabase {
    /// The migrated writer connection.
    pub db: sea_orm::DatabaseConnection,
    /// The writer/reader handles the state is built from; may carry DB metrics.
    pub handles: aster_forge_db::DbHandles,
    /// Forge's proof that its tables were migrated and verified on `db`.
    pub ready: ForgeReady,
    /// The clock the stores connected from `ready` read.
    pub clock: aster_forge_db::clock::Clock,
}

/// Builds a fully migrated `AppState` on an in-memory SQLite database.
pub async fn setup_state() -> AppState {
    setup_state_with_config(connect_in_memory().await, Arc::new(Config::default())).await
}

/// The one test `AppState` constructor: builds the state the way startup does, on
/// a migrated database and an explicit config: defaults seeded through the system
/// config store, the runtime config loaded from its rows.
pub async fn setup_state_with_config(database: TestDatabase, config: Arc<Config>) -> AppState {
    setup_state_with_mailbox(database, config, MemoryMailSender::default()).await
}

/// [`setup_state_with_config`] whose mail goes to `mailbox`, for tests that read what was sent.
/// The account flows' worker runs on the test's runtime until the runtime ends.
pub async fn setup_state_with_mailbox(
    database: TestDatabase,
    config: Arc<Config>,
    mailbox: MemoryMailSender,
) -> AppState {
    let (state, flow_worker) = state_and_flow_worker(
        database,
        config,
        mailbox,
        aster_yggdrasil_metrics::NoopMetrics::arc(),
    )
    .await;
    tokio::spawn(flow_worker.run(std::future::pending()));
    state
}

/// [`setup_state_with_mailbox`] with an explicit metrics recorder, for tests that
/// assert on recorded product and Forge instruments.
#[cfg(feature = "metrics")]
pub async fn setup_state_with_metrics(
    database: TestDatabase,
    config: Arc<Config>,
    metrics: aster_yggdrasil_metrics::SharedMetricsRecorder,
) -> AppState {
    let (state, flow_worker) =
        state_and_flow_worker(database, config, MemoryMailSender::default(), metrics).await;
    tokio::spawn(flow_worker.run(std::future::pending()));
    state
}

/// The test state and the account flows' worker, not yet running, for tests that run it as
/// startup does (the role's components).
pub async fn setup_state_and_flow_worker(
    database: TestDatabase,
    config: Arc<Config>,
) -> (AppState, FlowWorker) {
    state_and_flow_worker(
        database,
        config,
        MemoryMailSender::default(),
        aster_yggdrasil_metrics::NoopMetrics::arc(),
    )
    .await
}

async fn state_and_flow_worker(
    database: TestDatabase,
    config: Arc<Config>,
    mailbox: MemoryMailSender,
    metrics: aster_yggdrasil_metrics::SharedMetricsRecorder,
) -> (AppState, FlowWorker) {
    let TestDatabase {
        db: _,
        handles: db_handles,
        ready,
        clock,
    } = database;
    let system_config = system_config_store(&ready);
    let mail_outbox_store = MailOutboxStore::connect(&ready, RuntimeId::generate())
        .expect("the test mail outbox store should connect");
    let task_queue = aster_forge_tasks::TaskQueue::new(
        aster_forge_tasks::TaskStore::connect(&ready, RuntimeId::generate())
            .expect("the test task store should connect"),
        PRODUCT_NAMESPACE,
    );
    let audit_store = AuditLogStore::connect(&ready, db_handles.clone())
        .expect("the test audit store should connect");
    crate::services::ops::config::ensure_defaults(&system_config)
        .await
        .expect("test defaults should seed");
    crate::services::ops::config::rewrite_template_branding_description(
        &system_config,
        db_handles.writer(),
    )
    .await
    .expect("test branding rewrite should succeed");
    crate::services::auth::external::ensure_microsoft_tenant_options(db_handles.writer())
        .await
        .expect("test Microsoft tenant backfill should succeed");
    crate::services::user::group::ensure_default_group(
        db_handles.writer(),
        clock
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the test clock should read"),
    )
    .await
    .expect("test default user group should seed");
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
    let clock_source = clock.time_source();
    let rate_limiter = crate::api::middleware::rate_limit::start_rate_limiter(
        Arc::clone(&cache),
        &config.rate_limit,
        Arc::clone(&clock_source),
    )
    .await
    .expect("the test rate limiter should start");
    let audit_writer = Arc::new(AuditWriter::new(audit_store.clone()));
    let mail_sender = mailbox.sender();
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
    let texture_storage =
        crate::texture_storage::create_texture_store(&config.texture_storage, &metrics)
            .expect("test object storage should initialize");
    let (accounts, flow_worker) = AccountKernel::connect(
        &ready,
        AccountKernelInputs {
            auth: &config.auth,
            master_key: &config.secrets.master_key,
            runtime_config: &runtime_config,
            runtime_id: RuntimeId::generate(),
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
            time_source: Arc::clone(&clock_source),
        },
    )
    .await
    .expect("the account kernel should connect in test state");

    let state = AppState::from_parts(AppStateParts {
        db_handles,
        config: config.clone(),
        runtime_config,
        cache,
        texture_storage,
        mail_sender,
        config_sync: ConfigSyncRuntime::disabled_for(PRODUCT_NAMESPACE),
        metrics,
        audit_writer,
        audit_store,
        system_config,
        mail_outbox_store,
        clock,
        runtime_lease_store: aster_forge_runtime::RuntimeLeaseDbStore::connect(&ready, ())
            .expect("the test runtime lease store should connect"),
        scheduled_task_store: aster_forge_tasks::ScheduledTaskDbStore::connect(&ready, ())
            .expect("the test scheduled task store should connect"),
        mail_outbox,
        task_queue,
        rate_limiter,
        accounts,
        logging_health: Arc::new(aster_forge_logging::SinkHealth::default),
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

    (state, flow_worker)
}

/// The master key of every test configuration and database.
pub const TEST_MASTER_KEY: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The fixed keys tests seal the product secrets with.
pub fn secret_keys() -> aster_yggdrasil_migration::secrets::SecretKeys {
    aster_yggdrasil_migration::secrets::SecretKeys::new(
        aster_forge_crypto::MasterKey::new(TEST_MASTER_KEY).expect("the test master key is valid"),
    )
}

/// A request as Forge's client-address middleware leaves it (its `ClientAddress` and
/// `RequestOrigin`, resolved from a peer without trusted proxies), for tests that call a service
/// with an `HttpRequest`.
pub fn client_request() -> actix_web::HttpRequest {
    use actix_web::HttpMessage as _;
    use aster_forge_utils::net::{OriginFields, Scheme, TrustedProxies};

    let request = actix_web::test::TestRequest::default().to_http_request();
    let peer = std::net::IpAddr::from([198, 51, 100, 7]);
    let trusted = TrustedProxies::default();
    let client = trusted.client_address(peer, []);
    let origin = trusted.request_origin(
        peer,
        OriginFields {
            scheme: Scheme::Http,
            host: Some("panel.test"),
            forwarded_proto: None,
            forwarded_host: None,
        },
    );
    request.extensions_mut().insert(client);
    request.extensions_mut().insert(origin);
    request
}

/// Forge's source check of `request` for a sign-in step ([`client_request`]'s passes it): the
/// proof a test hands to a service that issues session cookies.
pub fn source_checked(
    state: &AppState,
    request: &actix_web::HttpRequest,
) -> aster_forge_auth::browser::SourceChecked {
    let headers = aster_forge_middleware::browser::BrowserHeaders::from_actix(request)
        .expect("the test request carries its origin");
    state
        .accounts()
        .browser(state.runtime_config())
        .check_source(
            &headers.request(),
            aster_forge_auth::browser::RequestSourceMode::OptionalWhenPresent,
        )
        .expect("the test request's source passes")
}

/// The password of every account [`create_account`] makes.
pub const TEST_ACCOUNT_PASSWORD: &str = "test-account-password-1";

/// An active account with its profile row, as the command line's administrator creates one
/// through Forge's flow (`create_account_in` with `Actor::Offline`: the address assumed, no
/// password change due), its password [`TEST_ACCOUNT_PASSWORD`]. `username` follows Yggdrasil's
/// username policy (4 to 16 ASCII letters, digits, `-` and `_`).
pub async fn create_account(
    state: &AppState,
    username: &str,
    email: &str,
    role: aster_yggdrasil_model::types::user::UserRole,
) -> AccountUser {
    use aster_forge_auth::AuthConnection;
    use aster_forge_auth::accounts::{AccountStatus, Created, NewAccount};
    use aster_forge_auth::sessions::{Actor, Recency};
    use aster_forge_validation::email::NormalizedEmail;

    use crate::db::repository::account_profile_repo::{self, NewAccountProfile};
    use crate::services::ops::audit::AuditRequestInfo;

    let username = super::accounts::USERNAME_POLICY
        .parse(username)
        .expect("a test username follows the username policy");
    let email = NormalizedEmail::parse(email).expect("a test address parses");
    let password = state
        .accounts()
        .credentials()
        .hash_new_password(TEST_ACCOUNT_PASSWORD)
        .await
        .expect("the test password meets the policy and hashes");
    let accounts = state.accounts().accounts();
    let flows = state.accounts().flows();
    let context = AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    };
    let id = aster_forge_db::transaction::with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> crate::errors::Result<i64> {
            let new = NewAccount {
                username: &username,
                email: &email,
                password: &password,
                must_change_password: false,
                status: AccountStatus::Active,
            };
            let Created::Held(created) = flows
                .create_account_in(auth, &Actor::Offline, new, Recency::Any, &context)
                .await?
            else {
                panic!("the test account's username and address are free");
            };
            let id = created.account().id().get();
            account_profile_repo::create(
                &created.auth().transaction(),
                NewAccountProfile {
                    id,
                    role,
                    display_name: None,
                    now: created.locked_at(),
                },
            )
            .await?;
            Ok(id)
        },
    )
    .await
    .expect("the test account should be created");
    AccountUser::find(
        state.reader_db(),
        accounts,
        aster_forge_auth::AccountId::new(id),
    )
    .await
    .expect("the test account should read")
    .expect("the test account exists")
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
    connect_in_memory_with_clock(crate::runtime::clock::system_clock()).await
}

/// [`connect_in_memory`] whose Forge stores read `clock`, for tests that date rows.
pub async fn connect_in_memory_with_clock(clock: aster_forge_db::clock::Clock) -> TestDatabase {
    let db = crate::db::connection::open_test_writer(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        pool_size: 1,
        retry_count: 0,
    })
    .await
    .expect("test database should connect");
    let ready = aster_yggdrasil_migration::Migrator::run(&db, clock.clone(), &secret_keys())
        .await
        .expect("test database migration should run");
    let handles = aster_forge_db::DbHandles::single(db.clone());
    TestDatabase {
        db,
        handles,
        ready,
        clock,
    }
}

/// [`connect_in_memory`] opened through the product's database connection path
/// with `metrics` attached, so query and pool instrumentation is live.
#[cfg(feature = "metrics")]
pub async fn connect_in_memory_with_metrics(
    metrics: &aster_yggdrasil_metrics::SharedMetricsRecorder,
) -> TestDatabase {
    let clock = crate::runtime::clock::system_clock();
    let prepared = crate::db::runtime::prepare_database(
        &DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        },
        metrics,
        clock.clone(),
        &secret_keys(),
    )
    .await
    .expect("test database should connect with metrics");
    let db = prepared.handles.writer().clone();
    TestDatabase {
        db,
        handles: prepared.handles,
        ready: prepared.ready,
        clock,
    }
}

/// A started audit writer that cannot confirm its records: its table is gone, so the one record
/// it holds stays unconfirmed past a flush deadline. For shutdown-tail and recovery tests.
pub async fn failed_audit_writer() -> AuditWriter {
    use aster_forge_audit::AuditLogDraft;
    use aster_yggdrasil_model::types::audit::AuditEntityType;

    let database = connect_in_memory().await;
    let store = AuditLogStore::connect(
        &database.ready,
        aster_forge_db::DbHandles::single(database.db.clone()),
    )
    .expect("the test audit store should connect");
    aster_forge_db::ExecuteSql::execute_sql(&database.db, "DROP TABLE aster_forge_audit_logs")
        .await
        .expect("the audit table should drop");
    let writer = AuditWriter::new(store);
    writer
        .start()
        .await
        .expect("the test audit writer should start");
    writer
        .record(AuditLogDraft {
            user_id: 0,
            action: "server_shutdown".into(),
            entity_type: AuditEntityType::SystemConfig.as_str().into(),
            entity_id: None,
            entity_name: Some("original name".into()),
            details: Some(r#"{"safe":true}"#.into()),
            ip_address: None,
            user_agent: None,
        })
        .await
        .expect("the writer should accept the record");
    assert!(
        writer
            .flush(tokio::time::Instant::now() + std::time::Duration::from_secs(5))
            .await
            .is_err(),
        "a writer without its table must not confirm the record"
    );
    writer
}

/// Returns once a spawned call has reached the test database's pool acquire and
/// pends there behind the held connection.
///
/// The interleaving tests hold the one writer connection and start the call
/// under test on a task; this replaces a sleep that guessed when that call
/// reached the pool. Tests run on the current-thread runtime, so yielding
/// polls the spawned call deterministically: its first poll ends at the pool's
/// acquire, which is pending while the holder keeps the only connection
/// (`with_transaction`'s first await is the connection). Extra yields are
/// idempotent — a pending task is not polled again without a wake — and the
/// pool assertions below pin the premise: the call may be queued, but it
/// cannot have taken the connection. SQLite keeps no lock-wait view (the
/// `tests::common::row_locks` counterpart reads one from PostgreSQL and
/// MySQL), so the pinned pool is the wait evidence.
pub async fn until_call_is_queued_on_the_pool(database: &sea_orm::DatabaseConnection) {
    let pool = database.get_sqlite_connection_pool();
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    let max = pool.options().get_max_connections();
    assert_eq!(
        pool.size(),
        max,
        "the holder should still keep the only connection"
    );
    assert_eq!(
        pool.num_idle(),
        0,
        "no connection should be idle while the holder keeps it"
    );
}
