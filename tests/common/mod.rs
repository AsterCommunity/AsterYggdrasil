//! Shared integration test helpers.

#![expect(
    dead_code,
    reason = "shared integration-test support exposes helpers used by different test binaries"
)]

pub mod accounts;
pub mod database;
pub mod request;
pub mod row_locks;

mod clock;
mod rate_limit;
mod state;

use aster_forge_mail::testing::MemoryMailSender;
use aster_yggdrasil::config::Config;
use aster_yggdrasil::config::definitions::CONFIG_REGISTRY;
use aster_yggdrasil::runtime::AppState;
use clock::system_clock;
use state::{
    build_state, build_state_without_flow_worker, migrated_database, open_database, test_config,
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
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await;
    (state, mailbox)
}

/// [`setup_with_mailbox`], with the account flows' worker ended again: a flow that queues a
/// mail (an activation link, a reset link) has it refused, as in a process whose worker
/// stopped. Mail never goes out of this state.
pub async fn setup_without_flow_worker() -> (AppState, MemoryMailSender) {
    let database_url = database::resolve_test_database_url().await;
    let mailbox = MemoryMailSender::default();
    let state = build_state_without_flow_worker(
        migrated_database(&database_url, system_clock()).await,
        test_config(&database_url),
        mailbox.sender(),
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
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
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
}

/// [`setup`] over a [`ManualClock`](aster_forge_utils::time::ManualClock) the
/// test moves: the state's stores, the challenge expiries and the GCRA
/// limiter's budget refills all read the returned clock, so time-driven
/// semantics run deterministically instead of on sleeps.
pub async fn setup_with_manual_clock() -> (AppState, aster_forge_utils::time::ManualClock) {
    let (clock, manual) = clock::manual_clock();
    let database_url = database::resolve_test_database_url().await;
    let state = build_state(
        migrated_database(&database_url, clock).await,
        test_config(&database_url),
        MemoryMailSender::default().sender(),
        std::sync::Arc::new(manual.clone()),
    )
    .await;
    (state, manual)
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
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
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
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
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
        database::TestDatabaseBackend::Postgres | database::TestDatabaseBackend::MySql => {
            database::resolve_test_database_url().await
        }
    };
    let first = setup_with_database_url(&database_url).await;
    let second = connect_peer_instance(&database_url).await;
    (first, second, guard)
}

/// [`setup`] on `clock`, sending mail through `mail_sender`: every Forge store (audit entries,
/// the mail outbox, settings) dates its rows by the clock, for tests that need rows at chosen
/// times or a mail retry that is due. Accounts and sessions keep the system clock.
pub async fn setup_with_clock(
    clock: &aster_forge_utils::time::ManualClock,
    mail_sender: Arc<dyn aster_forge_mail::MailSender>,
) -> AppState {
    let database_url = database::resolve_test_database_url().await;
    // Startup's shape: one time source behind both the stores' clock and the
    // GCRA limiter, so budget refills move with the clock the test sets.
    let time_source: Arc<dyn aster_forge_utils::time::TimeSource> = Arc::new(clock.clone());
    let clock = aster_forge_db::clock::Clock::new(Arc::clone(&time_source));
    build_state(
        migrated_database(&database_url, clock).await,
        test_config(&database_url),
        mail_sender,
        time_source,
    )
    .await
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
    // The captcha kernel holds its policy the way production's write path pushes it.
    aster_yggdrasil::services::auth::captcha::refresh_policy(state);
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
        assert!(body.get("data").and_then(|data| data.get("expires_in")).is_some_and(serde_json::Value::is_number));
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
        assert!(body.get("data").and_then(|data| data.get("expires_in")).is_some_and(serde_json::Value::is_number));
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
        assert!(body.get("data").and_then(|data| data.get("expires_in")).is_some_and(serde_json::Value::is_number));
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
        body.get("data")
            .and_then(|data| data.get("user"))
            .and_then(|user| user.get("id"))
            .and_then(serde_json::Value::as_i64)
            .unwrap()
    }};
}

/// Runs every due task of the product's queue to its end on the real consumers, as a worker
/// would, and returns how many dispatches claimed a task.
pub async fn run_due_tasks(state: &AppState) -> usize {
    aster_yggdrasil::runtime::tasks::task_consumers(state)
        .run_due()
        .await
        .expect("the due tasks should run")
        .claimed
}

/// The builtin Steve skin's hash: a preview of it renders without an upload.
pub const STEVE_HASH: &str = "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";

/// A hash that resolves to nothing: its preview fails for good (a record-not-found render never
/// retries), which is how the task tests obtain a terminally failed task.
pub const MISSING_TEXTURE_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// Queues a preview of `texture_hash` under `model` for the render variant `variant`, named
/// `display_name`, and returns the task's id.
pub async fn queue_preview_task(
    state: &AppState,
    texture_hash: &str,
    model: aster_yggdrasil::types::yggdrasil::MinecraftTextureModel,
    variant: &str,
    display_name: &str,
) -> i64 {
    use aster_yggdrasil::services::ops::task::TexturePreview;
    use aster_yggdrasil::services::ops::task::types::TexturePreviewGenerateTaskPayload;
    let task = aster_forge_tasks::NewTask::<TexturePreview>::new(
        display_name,
        TexturePreviewGenerateTaskPayload {
            texture_hash: texture_hash.to_owned(),
            texture_model: model,
        },
    )
    .target(format!("{texture_hash}/{variant}"));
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
        MISSING_TEXTURE_HASH,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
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
