//! Shared integration test helpers.

#![expect(
    dead_code,
    reason = "shared integration-test support exposes helpers used by different test binaries"
)]

pub mod accounts;
pub mod database;
pub mod request;
pub mod row_locks;

use aster_forge_audit::{AuditLogStore, AuditWriter};
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore, SystemConfigStoreConfig};
use aster_forge_db::schema::{ForgeReady, ForgeStore};
use aster_forge_mail::MailOutboxStore;
use aster_forge_mail::testing::MemoryMailSender;
use aster_forge_utils::id::RuntimeId;
use aster_yggdrasil::config::definitions::{CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS};
use aster_yggdrasil::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use aster_yggdrasil::config::{Config, PRODUCT_NAMESPACE};
use aster_yggdrasil::runtime::accounts::{AccountKernel, AccountKernelInputs};
use aster_yggdrasil::runtime::{AppState, AppStateParts};
use aster_yggdrasil::services::mail::outbox::{
    OutboxMailHandler, OutboxMailHandlerParts, mail_outbox,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

thread_local! {
    static LAST_CSRF_TOKENS_BY_SESSION: RefCell<HashMap<String, String>> =
        RefCell::new(HashMap::new());
}

/// The master key of every test configuration and database.
pub const TEST_MASTER_KEY: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The fixed keys tests seal the providers' client secrets with.
pub fn secret_keys() -> aster_yggdrasil_migration::secrets::SecretKeys {
    aster_yggdrasil_migration::secrets::SecretKeys::new(
        aster_forge_crypto::MasterKey::new(TEST_MASTER_KEY).expect("the test master key is valid"),
    )
}

pub async fn setup() -> AppState {
    setup_with_mailbox().await.0
}

/// [`setup`], with the in-memory mailbox the state sends through, for tests that read what
/// was sent.
pub async fn setup_with_mailbox() -> (AppState, MemoryMailSender) {
    let database_url = database::resolve_test_database_url().await;
    let mailbox = MemoryMailSender::default();
    let state = build_state(
        migrated_database(&database_url, system_clock()).await,
        test_config(&database_url),
        mailbox.sender(),
    )
    .await;
    (state, mailbox)
}

/// [`setup`] with `edit` applied to the test configuration first (rate limits, cache,
/// storage roots, trusted proxies).
pub async fn setup_with_config(edit: impl FnOnce(&mut Config)) -> AppState {
    let database_url = database::resolve_test_database_url().await;
    let mut config = test_config(&database_url);
    edit(&mut config);
    build_state(
        migrated_database(&database_url, system_clock()).await,
        config,
        MemoryMailSender::default().sender(),
    )
    .await
}

/// Like [`setup`], but with storage and temp roots isolated to a fresh temp
/// directory, so tests that touch preview caches never see objects written by
/// other tests (or by a developer's local instance running in this directory).
pub async fn setup_with_isolated_storage() -> (AppState, aster_forge_utils::raii::TempDirGuard) {
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-isolated-storage-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(root.join("tmp")).expect("isolated storage root should create");
    // The guard cleans up even when an assertion panics mid-test.
    let guard = aster_forge_utils::raii::TempDirGuard::new(root, "isolated storage test");
    let root = guard.path().to_path_buf();
    let state = setup_with_config(|config| {
        config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
        config.server.temp_dir = root.join("tmp").to_string_lossy().into_owned();
    })
    .await;
    (state, guard)
}

/// [`setup`] on a memory cache.
pub async fn setup_with_memory_cache() -> AppState {
    setup_with_config(|config| config.cache = memory_cache_config()).await
}

/// A memory cache with a 60 second default TTL.
pub fn memory_cache_config() -> aster_forge_cache::CacheConfig {
    aster_forge_cache::CacheConfig {
        backend: "memory".to_string(),
        default_ttl: 60,
        ..Default::default()
    }
}

pub async fn setup_with_database_url(database_url: &str) -> AppState {
    build_state(
        migrated_database(database_url, system_clock()).await,
        test_config(database_url),
        MemoryMailSender::default().sender(),
    )
    .await
}

/// Builds another application instance against an already migrated and
/// seeded database: its own connection pools, cache, and storage, as a
/// second server process would have.
pub async fn connect_peer_instance(database_url: &str) -> AppState {
    build_state(
        open_database(database_url, system_clock()).await,
        test_config(database_url),
        MemoryMailSender::default().sender(),
    )
    .await
}

/// Two instances sharing one database. SQLite uses a file so both pools see
/// the same data; the returned guard removes it.
pub async fn setup_instance_pair() -> (AppState, AppState, aster_forge_utils::raii::TempDirGuard) {
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-instance-pair-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).expect("instance pair root should create");
    let guard = aster_forge_utils::raii::TempDirGuard::new(root, "instance pair test");
    let database_url = match database::configured_test_database_backend() {
        database::TestDatabaseBackend::Sqlite => format!(
            "sqlite://{}?mode=rwc",
            guard.path().join("shared.sqlite").display()
        ),
        _ => database::resolve_test_database_url().await,
    };
    let first = setup_with_database_url(&database_url).await;
    let second = connect_peer_instance(&database_url).await;
    (first, second, guard)
}

/// An opened, migrated database: the handles, Forge's proof its tables were migrated, and the
/// clock the stores connected from that proof read.
struct TestDatabase {
    handles: aster_forge_db::DbHandles,
    ready: ForgeReady,
    clock: aster_forge_db::clock::Clock,
}

/// The process clock over the system wall clock, as startup builds it.
fn system_clock() -> aster_forge_db::clock::Clock {
    aster_yggdrasil::runtime::clock::system_clock()
}

/// [`setup`] on `clock`, sending mail through `mail_sender`: every Forge store (audit entries,
/// the mail outbox, settings) dates its rows by the clock, for tests that need rows at chosen
/// times or a mail retry that is due. Accounts and sessions keep the system clock.
pub async fn setup_with_clock(
    clock: &aster_forge_utils::time::ManualClock,
    mail_sender: Arc<dyn aster_forge_mail::MailSender>,
) -> AppState {
    let database_url = database::resolve_test_database_url().await;
    let clock = aster_forge_db::clock::Clock::new(Arc::new(clock.clone()));
    build_state(
        migrated_database(&database_url, clock).await,
        test_config(&database_url),
        mail_sender,
    )
    .await
}

/// Opens `database_url` and runs the migrations as startup does. On an already migrated
/// database (a peer instance, a MySQL schema clone) the run applies nothing and only returns
/// the proof the stores connect from.
async fn open_database(database_url: &str, clock: aster_forge_db::clock::Clock) -> TestDatabase {
    let writer = database::open_writer(database_url).await;
    let ready =
        aster_yggdrasil_migration::Migrator::run(writer.writer(), clock.clone(), &secret_keys())
            .await
            .expect("test database migrations should run");
    let handles = writer
        .attach_reader()
        .await
        .expect("the test database reader should attach");
    TestDatabase {
        handles,
        ready,
        clock,
    }
}

/// A fresh database for `database_url`, migrated and seeded as a first start seeds it:
/// the setting defaults, the built-in session forward servers and the signature key.
async fn migrated_database(
    database_url: &str,
    clock: aster_forge_db::clock::Clock,
) -> TestDatabase {
    if database::should_use_mysql_schema_template(database_url) {
        let writer = database::open_writer(database_url).await;
        database::clone_mysql_schema_from_template(writer.writer()).await;
        writer
            .close()
            .await
            .expect("the schema clone connection should close");
    }
    let database = open_database(database_url, clock).await;
    let system_config = system_config_store(&database.ready);
    let writer = database.handles.writer();
    aster_yggdrasil::services::ops::config::ensure_defaults(&system_config)
        .await
        .expect("system config defaults should seed");
    aster_yggdrasil::services::yggdrasil::session_forward::ensure_builtin_servers(
        writer,
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    )
    .await
    .expect("yggdrasil session forward defaults should seed");
    aster_yggdrasil::services::yggdrasil::signature::ensure_signature_key(
        &system_config,
        writer,
        &secret_keys(),
    )
    .await
    .expect("yggdrasil signature key should initialize");
    database
}

/// Forge's system config store with the product registry, as startup connects it.
fn system_config_store(ready: &ForgeReady) -> SystemConfigStore {
    SystemConfigStore::connect(
        ready,
        SystemConfigStoreConfig::new(&CONFIG_REGISTRY, DEPRECATED_SYSTEM_CONFIG_KEYS),
    )
    .expect("the test system config store should connect")
}

/// The integration test configuration: a per-test temp dir, a fixed JWT secret, insecure
/// bootstrap cookies (plain HTTP test requests) and no per-IP rate limits.
fn test_config(database_url: &str) -> Config {
    let test_dir = format!("/tmp/asteryggdrasil-test-{}", uuid::Uuid::new_v4());
    let temp_dir = format!("{test_dir}/temp");
    std::fs::create_dir_all(&temp_dir).expect("test temp dir should exist");
    Config {
        server: aster_yggdrasil::config::ServerConfig {
            temp_dir,
            ..Default::default()
        },
        database: aster_forge_db::DatabaseConfigInput {
            url: Some(database_url.into()),
            pool_size: 1,
            retry_count: 0,
        },
        auth: aster_yggdrasil::config::AuthConfig {
            jwt_secret: secrecy::SecretString::from(
                "test-secret-key-for-integration-tests".to_string(),
            ),
            ..Default::default()
        },
        // The key the test databases' migrations sealed with, as one configuration holds it.
        secrets: aster_yggdrasil::config::secrets::SecretsConfig {
            master_key: aster_forge_crypto::MasterKey::new(TEST_MASTER_KEY)
                .expect("the test master key is valid"),
        },
        rate_limit: aster_yggdrasil::config::RateLimitConfig {
            enabled: false,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Builds the state the way startup does, on `database`: the Forge stores from its proof,
/// the runtime settings loaded from the stored rows, and mail going to `mailbox`.
async fn build_state(
    database: TestDatabase,
    config: Config,
    mail_sender: Arc<dyn aster_forge_mail::MailSender>,
) -> AppState {
    let TestDatabase {
        handles,
        ready,
        clock,
    } = database;
    let config = Arc::new(config);
    let _ = aster_yggdrasil::config::set_config_for_test(Arc::clone(&config));

    let system_config = system_config_store(&ready);
    let runtime_config = Arc::new(
        aster_yggdrasil::config::RuntimeConfig::load_at_startup(
            system_config
                .list_all()
                .await
                .expect("the stored settings should list"),
        )
        .expect("the stored settings should load"),
    );
    let audit_store = AuditLogStore::connect(&ready, handles.clone())
        .expect("the test audit store should connect");
    let mail_outbox_store = MailOutboxStore::connect(&ready, RuntimeId::generate())
        .expect("the test mail outbox store should connect");
    let cache = test_cache(&config.cache).await;
    let audit_writer = Arc::new(AuditWriter::new(audit_store.clone()));
    let mail_outbox = mail_outbox(
        mail_outbox_store.clone(),
        OutboxMailHandler::new(OutboxMailHandlerParts {
            runtime_config: Arc::clone(&runtime_config),
            system_config: system_config.clone(),
            mail_sender: Arc::clone(&mail_sender),
            audit_writer: Arc::clone(&audit_writer),
            audit_store: audit_store.clone(),
        }),
    );
    let rate_limiter = rate_limiter_for(&cache, &config.rate_limit).await;
    let task_queue = aster_forge_tasks::TaskQueue::new(
        aster_forge_tasks::TaskStore::connect(&ready, RuntimeId::generate())
            .expect("the test task store should connect"),
        PRODUCT_NAMESPACE,
    );
    let texture_storage =
        aster_yggdrasil::texture_storage::create_texture_store(&config.texture_storage)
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
            purge_effects: aster_yggdrasil::services::commit_effects::EffectHandles::new(
                Arc::clone(&cache),
                handles.writer().clone(),
                clock.clone(),
                Arc::clone(&texture_storage),
            ),
            time_source: Arc::new(aster_forge_utils::time::SystemClock),
        },
    )
    .await
    .expect("the test account kernel should connect");
    let state = AppState::from_parts(AppStateParts {
        rate_limiter,
        db_handles: handles,
        config: Arc::clone(&config),
        runtime_config,
        cache,
        texture_storage,
        mail_sender,
        config_sync: ConfigSyncRuntime::disabled(PRODUCT_NAMESPACE, RuntimeId::generate()),
        metrics: aster_forge_metrics::NoopMetrics::arc(),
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
        accounts,
        task_queue,
    })
    .expect("integration test AppState should build");

    // Mail goes to the in-memory mailbox; SMTP settings only have to be complete for the
    // outbox to deliver. They are stored, as an administrator saves them, so the mail-only
    // switches (activation, sign-in codes) accept being turned on.
    store_setting(&state, MAIL_SMTP_HOST.key(), "smtp.example.com").await;
    store_setting(&state, MAIL_FROM_ADDRESS.key(), "noreply@example.com").await;

    // The runtime component bundle never runs in this process, so start the
    // writer here for audit-writing endpoints under test.
    state
        .audit_writer()
        .start()
        .await
        .expect("integration test audit writer should start");
    // The account flows' worker runs on the test's runtime until the runtime ends, as the
    // role's component runs it in a server process.
    tokio::spawn(flow_worker.run(std::future::pending()));

    state
}

/// The test app's own origin (`actix-web`'s default host): a page of the site, for the
/// session-less steps that must name their source.
pub const BROWSER_ORIGIN: &str = "http://localhost:8080";

pub fn bearer_header(access_token: impl AsRef<str>) -> (&'static str, String) {
    ("Authorization", format!("Bearer {}", access_token.as_ref()))
}

pub fn access_cookie_header(access_token: impl AsRef<str>) -> String {
    let access_token = access_token.as_ref();
    let csrf_token = csrf_token_for(access_token);
    pin_csrf_token_for_current_thread(access_token, &csrf_token);
    format!("ygg-access={access_token}; ygg-csrf={csrf_token}")
}

pub fn refresh_cookie_header(
    refresh_token: impl AsRef<str>,
    csrf_token: impl AsRef<str>,
) -> String {
    let refresh_token = refresh_token.as_ref();
    let csrf_token = csrf_token.as_ref();
    pin_csrf_token_for_current_thread(refresh_token, csrf_token);
    format!("ygg-refresh={refresh_token}; ygg-csrf={csrf_token}")
}

pub fn access_and_refresh_cookie_header(
    access_token: impl AsRef<str>,
    refresh_token: impl AsRef<str>,
    csrf_token: impl AsRef<str>,
) -> String {
    let access_token = access_token.as_ref();
    let refresh_token = refresh_token.as_ref();
    let csrf_token = csrf_token.as_ref();
    pin_csrf_token_for_current_thread(access_token, csrf_token);
    pin_csrf_token_for_current_thread(refresh_token, csrf_token);
    format!("ygg-access={access_token}; ygg-refresh={refresh_token}; ygg-csrf={csrf_token}")
}

pub fn csrf_header(csrf_token: impl AsRef<str>) -> (&'static str, String) {
    ("X-CSRF-Token", csrf_token.as_ref().to_string())
}

fn csrf_tokens_by_session() -> &'static Mutex<HashMap<String, String>> {
    static TOKENS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remember_csrf_token(session_token: &str, csrf_token: &str) {
    csrf_tokens_by_session()
        .lock()
        .expect("csrf token map should lock")
        .insert(session_token.to_string(), csrf_token.to_string());
}

fn pin_csrf_token_for_current_thread(session_token: &str, csrf_token: &str) {
    LAST_CSRF_TOKENS_BY_SESSION.with(|tokens| {
        tokens
            .borrow_mut()
            .insert(session_token.to_string(), csrf_token.to_string());
    });
}

pub fn csrf_token_for(session_token: impl AsRef<str>) -> String {
    let token = session_token.as_ref();
    if let Some(csrf_token) =
        LAST_CSRF_TOKENS_BY_SESSION.with(|tokens| tokens.borrow().get(token).cloned())
    {
        return csrf_token;
    }

    csrf_tokens_by_session()
        .lock()
        .expect("csrf token map should lock")
        .get(token)
        .cloned()
        .unwrap_or_else(|| panic!("missing csrf token for session token: {token}"))
}

pub fn csrf_header_for(session_token: impl AsRef<str>) -> (&'static str, String) {
    csrf_header(csrf_token_for(session_token))
}

/// The value of the cookie `name` a response sets, under Forge's name for it (`ygg-access`,
/// `ygg-refresh`, `ygg-csrf`, or an external sign-in's), with or without the `__Host-` prefix an
/// HTTPS origin adds. Reading a session cookie also remembers the session's CSRF token for
/// [`csrf_header_for`].
pub fn extract_cookie<B>(resp: &actix_web::dev::ServiceResponse<B>, name: &str) -> Option<String> {
    let value = resp
        .headers()
        .get_all(actix_web::http::header::SET_COOKIE)
        .filter_map(|value| value.to_str().ok())
        .find_map(|raw| {
            raw.split(';')
                .next()
                .map(|pair| pair.trim_start_matches("__Host-"))
                .and_then(|pair| pair.strip_prefix(&format!("{name}=")))
                .map(str::to_string)
        })?;

    if matches!(name, "ygg-access" | "ygg-refresh")
        && let Some(csrf_token) = resp
            .headers()
            .get_all(actix_web::http::header::SET_COOKIE)
            .filter_map(|value| value.to_str().ok())
            .find_map(|raw| {
                raw.split(';')
                    .next()
                    .map(|pair| pair.trim_start_matches("__Host-"))
                    .and_then(|pair| pair.strip_prefix("ygg-csrf="))
                    .map(str::to_string)
            })
    {
        remember_csrf_token(&value, &csrf_token);
    }

    Some(value)
}

/// Sends every due outbox mail, as the dispatcher's runner would: passes until one claims
/// nothing.
pub async fn flush_mail_outbox(state: &AppState) {
    for _ in 0..32 {
        let stats = state
            .mail_outbox()
            .dispatch_pass()
            .await
            .expect("a mail outbox dispatch pass should run");
        if stats.claimed == 0 {
            return;
        }
    }
    panic!("the mail outbox still had due mail after 32 passes");
}

fn extract_token_from_content(content: &str, marker: &str) -> Option<String> {
    let (_, suffix) = content.split_once(marker)?;
    let encoded: String = suffix
        .chars()
        .take_while(|ch| !matches!(ch, '"' | '\'' | '<' | '>' | '&' | ' ' | '\r' | '\n'))
        .collect();
    if encoded.is_empty() {
        return None;
    }

    urlencoding::decode(&encoded)
        .ok()
        .map(|value| value.into_owned())
}

pub fn extract_token_from_mail_message(
    message: &aster_forge_mail::MailMessage,
    marker: &str,
) -> Option<String> {
    extract_token_from_content(&message.text_body, marker)
        .or_else(|| extract_token_from_content(&message.html_body, marker))
}

/// The audit entries recorded with `action`, newest first (at most 200), after flushing the
/// audit writer.
pub async fn audit_entries(
    state: &AppState,
    action: aster_yggdrasil::services::ops::audit::AuditAction,
) -> Vec<aster_yggdrasil::services::ops::audit::AuditLogEntry> {
    let filters = aster_yggdrasil::services::ops::audit::AuditLogFilters {
        action: Some(action.as_str().to_string()),
        ..Default::default()
    };
    aster_yggdrasil::services::ops::audit::recent(state, filters, 200)
        .await
        .expect("the audit log should read")
}

/// Stores `value` for `key` through the system config store, as an administrator's write
/// does, and applies the saved row to this instance's runtime settings.
pub async fn store_setting(
    state: &AppState,
    key: &str,
    value: &str,
) -> aster_forge_config::system::SystemConfigEntry {
    let values = state.runtime_config.values();
    let saved = state
        .system_config()
        .upsert(aster_forge_config::system::SystemConfigUpsert {
            value: CONFIG_REGISTRY
                .storage_value(values.as_ref(), key, value)
                .expect("the test setting value should be valid"),
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .expect("the test setting should store");
    values.apply(saved.clone());
    refresh_flow_policy(state);
    saved
}

/// Applies `key` with the text `value` to `state`'s settings without storing it, as a reload
/// does: the settings, then the account flows' policy (activation, registration, the public site
/// URL its mailed links point at).
pub fn apply_setting(state: &AppState, key: &str, value: &str) {
    state
        .runtime_config
        .values()
        .apply(system_config_model(key, value));
    refresh_flow_policy(state);
}

/// Hands the account flows the policy `state`'s settings give now, as a reload does.
fn refresh_flow_policy(state: &AppState) {
    use aster_yggdrasil::runtime::AccountRuntimeState as _;

    state.accounts().refresh_flow_policy(&state.runtime_config);
}

/// A stored setting row of `key` with the text `value` and the registry's metadata, for
/// [`apply_setting`].
fn system_config_model(key: &str, value: &str) -> aster_forge_config::system::SystemConfigEntry {
    CONFIG_REGISTRY.apply_definition(aster_forge_config::system::SystemConfigEntry {
        id: 0,
        key: key.to_string(),
        value: value.to_string(),
        value_type: aster_forge_config::system::ConfigValueType::String,
        requires_restart: false,
        is_sensitive: false,
        source: aster_forge_config::system::ConfigSource::System,
        visibility: aster_forge_config::system::ConfigVisibility::Private,
        namespace: String::new(),
        category: String::new(),
        description: String::new(),
        updated_at: aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
        updated_by: None,
    })
}

/// Test helper: Builds an actix test app wired to the given app state.
#[macro_export]
macro_rules! create_test_app {
    ($state:expr) => {{
        use actix_web::{test, web};

        let state = $state;
        let metrics = state.metrics.clone();
        let rate_limits = state.ip_rate_limits.clone();
        let trusted_proxies = state.config.network_trust.trusted_proxies.clone();

        test::init_service(
            aster_yggdrasil::api::http::product_app(trusted_proxies)
                .app_data(web::PayloadConfig::new(10 * 1024 * 1024))
                .app_data(web::JsonConfig::default().limit(1024 * 1024))
                .app_data(web::Data::new(metrics))
                .app_data(web::Data::new(state))
                .service(
                    web::scope(aster_yggdrasil::config::yggdrasil::DEFAULT_YGGDRASIL_API_ROOT)
                        .configure(|cfg| {
                            aster_yggdrasil::api::routes::yggdrasil::configure(cfg, &rate_limits)
                        }),
                )
                .service(aster_yggdrasil::api::routes::health::routes(
                    &aster_yggdrasil::config::Config::default().observability,
                ))
                .service(web::scope("/api/v1").configure(|cfg| {
                    aster_yggdrasil::api::routes::configure_api(cfg, &rate_limits)
                }))
                .service(aster_yggdrasil::api::routes::frontend::routes(
                    web::Data::new(
                        aster_yggdrasil::api::routes::frontend::FrontendSite::embedded(),
                    ),
                )),
        )
        .await
    }};
}

/// Test helper: Asserts an app call ends with the expected HTTP status, covering both success and error responses.
#[macro_export]
macro_rules! assert_service_status {
    ($app:expr, $req:expr, $status:expr) => {{
        use actix_web::test;

        let result = test::try_call_service(&$app, $req).await;
        match result {
            Ok(resp) => assert_eq!(resp.status(), $status),
            Err(err) => assert_eq!(err.error_response().status(), $status),
        }
    }};
    ($app:expr, $req:expr, $status:expr, $msg:expr) => {{
        use actix_web::test;

        let result = test::try_call_service(&$app, $req).await;
        match result {
            Ok(resp) => assert_eq!(resp.status(), $status, $msg),
            Err(err) => assert_eq!(err.error_response().status(), $status, $msg),
        }
    }};
}

/// Test helper: Completes first-run setup and returns the admin session token.
#[macro_export]
macro_rules! setup_admin {
    ($app:expr) => {{
        use actix_web::test;
        use serde_json::Value;

        let req = $crate::common::request::post()
            .uri("/api/v1/auth/setup")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "username": "admin",
                "email": "admin@example.com",
                "password": "password1234"
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "admin setup should return 200");
        let access_token =
            $crate::common::extract_cookie(&resp, "ygg-access").expect("admin setup access cookie missing");
        let body: Value = test::read_body_json(resp).await;
        assert!(body["data"]["expires_in"].is_number());
        access_token
    }};
}

/// Test helper: Registers a user account and returns the activation token response.
#[macro_export]
macro_rules! register_user {
    ($app:expr, $username:expr, $email:expr, $password:expr) => {{
        use actix_web::test;
        use serde_json::Value;

        let req = $crate::common::request::post()
            .uri("/api/v1/auth/register")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "username": $username,
                "email": $email,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "register should return 200");
        let access_token =
            $crate::common::extract_cookie(&resp, "ygg-access").expect("register access cookie missing");
        let body: Value = test::read_body_json(resp).await;
        assert!(body["data"]["expires_in"].is_number());
        access_token
    }};
}

/// Test helper: Logs a user in and returns the access token response.
#[macro_export]
macro_rules! login_user {
    ($app:expr, $identifier:expr, $password:expr) => {{
        use actix_web::test;
        use serde_json::Value;

        let req = $crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "identifier": $identifier,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "login should return 200");
        let access_token =
            $crate::common::extract_cookie(&resp, "ygg-access").expect("login access cookie missing");
        let body: Value = test::read_body_json(resp).await;
        assert!(body["data"]["expires_in"].is_number());
        access_token
    }};
}

/// Test helper: Registers and activates a fresh user, returning the login response.
#[macro_export]
macro_rules! register_and_login {
    ($app:expr) => {{
        use actix_web::test;

        let req = $crate::common::request::post()
            .uri("/api/v1/auth/register")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "username": "testuser",
                "email": "test@example.com",
                "password": "password123"
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "register should return 200");

        let req = $crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "identifier": "testuser",
                "password": "password123"
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "login should return 200");
        let access =
            $crate::common::extract_cookie(&resp, "ygg-access").expect("access cookie missing");
        let refresh =
            $crate::common::extract_cookie(&resp, "ygg-refresh").expect("refresh cookie missing");
        (access, refresh)
    }};
}

/// Test helper: Creates a user as an admin and returns the admin API response.
#[macro_export]
macro_rules! admin_create_user {
    ($app:expr, $admin_token:expr, $username:expr, $email:expr, $password:expr) => {{
        use actix_web::test;
        use serde_json::Value;

        let req = $crate::common::request::post()
            .uri("/api/v1/admin/users")
            .insert_header(("Cookie", $crate::common::access_cookie_header(&$admin_token)))
            .insert_header($crate::common::csrf_header_for(&$admin_token))
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "username": $username,
                "email": $email,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        if resp.status() != 201 {
            let status = resp.status();
            let body: Value = test::read_body_json(resp).await;
            panic!("admin create user should return 201, got {status}: {body}");
        }
        let body: Value = test::read_body_json(resp).await;
        body["data"]["user"]["id"].as_i64().unwrap()
    }};
}

/// Runs every due task of the product's queue to its end on the real consumers, as a worker
/// would, and returns how many attempts ran.
pub async fn run_due_tasks(state: &AppState) -> usize {
    aster_yggdrasil::runtime::tasks::task_consumers(state)
        .run_due()
        .await
        .expect("the due tasks should run")
}

/// The builtin Steve skin's hash: a preview of it renders without an upload under the default
/// model, and fails for good under the slim model, a variant that does not exist.
pub const STEVE_HASH: &str = "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";

/// Queues a preview of the builtin Steve skin under `model` for the render variant `variant`,
/// named `display_name`, and returns the task's id.
pub async fn queue_preview_task(
    state: &AppState,
    model: aster_yggdrasil::types::yggdrasil::MinecraftTextureModel,
    variant: &str,
    display_name: &str,
) -> i64 {
    use aster_yggdrasil::services::ops::task::TexturePreview;
    use aster_yggdrasil::services::ops::task::types::TexturePreviewGenerateTaskPayload;
    let task = aster_forge_tasks::NewTask::<TexturePreview>::new(
        display_name,
        TexturePreviewGenerateTaskPayload {
            texture_hash: STEVE_HASH.to_owned(),
            texture_model: model,
        },
    )
    .target(format!("{STEVE_HASH}/{variant}"));
    state
        .task_queue()
        .ensure(task)
        .await
        .expect("the preview task should queue")
        .into_task()
        .id()
}

/// Writes `assignment` on task `id`, as an imported row or an operator's repair would hold it.
pub async fn set_task_column(state: &AppState, id: i64, assignment: &str) {
    use sea_orm::ConnectionTrait;
    state
        .writer_db()
        .execute_raw(sea_orm::Statement::from_string(
            state.writer_db().get_database_backend(),
            format!("UPDATE aster_forge_tasks SET {assignment} WHERE id = {id}"),
        ))
        .await
        .expect("the task column should update");
}

/// A failed preview task an operator may retry, after `attempts` counted attempts.
pub async fn failed_retryable_task(state: &AppState, display_name: &str, attempts: u32) -> i64 {
    let id = queue_preview_task(
        state,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Slim,
        display_name,
        display_name,
    )
    .await;
    assert_eq!(run_due_tasks(state).await, 1);
    set_task_column(
        state,
        id,
        &format!("failure_retry = 'manual', attempt_count = {attempts}"),
    )
    .await;
    id
}

/// Builds `config`'s cache as startup does, failing the test when it cannot.
pub async fn test_cache(
    config: &aster_forge_cache::CacheConfig,
) -> std::sync::Arc<dyn aster_forge_cache::CacheBackend> {
    aster_forge_cache::create_cache(
        config,
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("the test cache should build")
}

/// The process's GCRA limiter on `cache`, as startup builds it, with the default tiers.
pub async fn rate_limiter(
    cache: &std::sync::Arc<dyn aster_forge_cache::CacheBackend>,
) -> aster_forge_cache::GcraLimiter {
    rate_limiter_for(cache, &aster_yggdrasil::config::RateLimitConfig::default()).await
}

/// The process's GCRA limiter on `cache` for `config`, as startup builds it.
pub async fn rate_limiter_for(
    cache: &std::sync::Arc<dyn aster_forge_cache::CacheBackend>,
    config: &aster_yggdrasil::config::RateLimitConfig,
) -> aster_forge_cache::GcraLimiter {
    aster_yggdrasil::api::middleware::rate_limit::start_rate_limiter(
        std::sync::Arc::clone(cache),
        config,
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("the test rate limiter should start")
}
