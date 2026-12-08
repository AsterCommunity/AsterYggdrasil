//! Auth test helpers: the login failure backoff fixture, auth runtime installation, signature
//! key sealing, verification link and cooldown manipulation, and login identifiers.

use aster_forge_utils::time::{ManualClock, TimeSource};
use aster_yggdrasil::runtime::AppState;
use secrecy::ExposeSecret;
use std::sync::Arc;

/// The verification master key of the test configuration.
pub(super) fn test_verification_key() -> aster_forge_crypto::MasterKey {
    aster_forge_crypto::MasterKey::new(aster_yggdrasil::config::TEST_VERIFICATION_SECRET_KEY)
        .expect("the test verification master key should be valid")
}

/// Rate limiting on (the login failure backoff follows the static switch)
/// with token buckets wide enough that only the backoff can reject, a memory
/// cache, and one time source, the returned manual clock, for the state's
/// clock, its Forge stores, the rate limiter, the login backoff and the JWT
/// signer and verifier, as startup wires them: backoff windows pass only when a
/// test advances it, however slow the password hashes run.
pub async fn setup_with_login_backoff() -> (AppState, ManualClock) {
    let (base, clock) = with_manual_clock(&super::setup().await).await;
    let mut config = (*base.config).clone();
    let wide = aster_yggdrasil::config::RateLimitTier {
        seconds_per_request: std::num::NonZeroU64::new(1).unwrap(),
        burst_size: std::num::NonZeroU32::new(1_000).unwrap(),
    };
    config.rate_limit = aster_yggdrasil::config::RateLimitConfig {
        enabled: true,
        auth: wide.clone(),
        public: wide.clone(),
        api: wide.clone(),
        write: wide,
        ..Default::default()
    };
    let cache = aster_forge_cache::create_cache(
        &aster_forge_cache::CacheConfig {
            backend: "memory".to_string(),
            default_ttl: 60,
            ..Default::default()
        },
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    let time_source: Arc<dyn TimeSource> = Arc::new(clock.clone());
    let rate_limiter = super::memory_rate_limiter(cache.clone(), time_source.clone()).await;
    let runtime_config =
        install_runtime_config(&base.forge_stores, &config, cache.clone(), time_source).await;
    let state = super::rebuild_state(&base, |parts| {
        parts.config = Arc::new(config);
        parts.runtime_config = runtime_config;
        parts.cache = cache;
        parts.rate_limiter = rate_limiter;
        parts.mail_sender = aster_forge_mail::memory_sender();
        parts.metrics = aster_forge_metrics::NoopMetrics::arc();
    });
    let saved = state
        .forge_stores
        .system_config
        .upsert(aster_forge_config::SystemConfigUpsert {
            key: aster_yggdrasil::config::definitions::PUBLIC_SITE_URL_KEY,
            value: r#"["http://localhost"]"#,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .expect("public_site_url config should update");
    state.runtime_config().apply(saved);
    (state, clock)
}

/// A runtime config reloaded from `stores` with the auth runtimes of `config`
/// installed: its signature master key, a login failure backoff on `cache`
/// that follows `config.rate_limit.enabled`, and `time_source`, the one the
/// state's clock wraps, for the backoff and the JWT signer and verifier.
pub async fn install_runtime_config(
    stores: &aster_yggdrasil::db::ForgeStores,
    config: &aster_yggdrasil::config::Config,
    cache: Arc<dyn aster_forge_cache::CacheBackend>,
    time_source: Arc<dyn TimeSource>,
) -> Arc<aster_yggdrasil::config::RuntimeConfig> {
    let runtime_config = Arc::new(aster_yggdrasil::config::RuntimeConfig::new());
    runtime_config
        .reload(&stores.system_config)
        .await
        .expect("runtime config should reload");
    runtime_config
        .install_auth_runtimes(
            config.auth.jwt_secret.expose_secret(),
            config.auth.password_hash_max_concurrency,
            aster_yggdrasil::services::auth::credentials::login_backoff(
                &config.rate_limit,
                cache,
                time_source.clone(),
            ),
            config
                .auth
                .signature_key_master_key()
                .expect("test config should carry a valid signature master key"),
            time_source,
        )
        .await
        .expect("auth runtimes should install");
    runtime_config
}

/// A fresh RSA signature private key sealed with `state`'s signature master key, in the form
/// the `yggdrasil_signature_private_key` row stores.
pub fn seal_new_signature_key(state: &AppState) -> String {
    use rsa::pkcs8::{EncodePrivateKey, LineEnding};
    let pem = rsa::RsaPrivateKey::new(&mut rand::rng(), 2048)
        .expect("the test signature key should generate")
        .to_pkcs8_pem(LineEnding::LF)
        .expect("the test signature key should encode");
    state
        .runtime_config()
        .auth_runtimes()
        .expect("test auth runtimes should be installed")
        .signature_key_sealer()
        .seal(
            aster_yggdrasil::config::yggdrasil::SIGNATURE_KEY_AAD,
            pem.as_bytes(),
        )
        .expect("the test signature key should seal")
}

/// Moves `clock` past the longest verification link lifetime `state`'s runtime config sets
/// (activation, password reset, email change), so every outstanding link has expired. The
/// verification stores read that clock (see [`with_manual_clock`]).
pub fn expire_verification_links(state: &AppState, clock: &ManualClock) {
    let policy = aster_yggdrasil::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    )
    .expect("the verification policy should load");
    let longest = policy
        .register_activation_ttl
        .as_secs()
        .max(policy.contact_change_ttl.as_secs())
        .max(policy.password_reset_ttl.as_secs());
    clock.advance(seconds(longest) + chrono::TimeDelta::seconds(1));
}

/// Moves `clock` past the longest verification send cooldown `state`'s runtime config sets, so
/// every running cooldown has ended. Shorter than every link lifetime by default, so links
/// issued before stay valid.
pub fn clear_verification_cooldowns(state: &AppState, clock: &ManualClock) {
    let policy = aster_yggdrasil::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    )
    .expect("the verification policy should load");
    let longest = policy
        .resend_cooldown
        .as_secs()
        .max(policy.password_reset_request_cooldown.as_secs());
    clock.advance(seconds(longest) + chrono::TimeDelta::seconds(1));
}

fn seconds(value: u32) -> chrono::TimeDelta {
    chrono::TimeDelta::seconds(i64::from(value))
}

/// Parses a login identifier under the product's username policy.
pub fn login_identifier(input: &str) -> aster_forge_validation::login::LoginIdentifier {
    aster_forge_validation::login::LoginIdentifier::parse(
        input,
        &aster_yggdrasil::config::auth_runtime::USERNAME_POLICY,
    )
    .expect("test identifiers should parse")
}

/// A state like `base` whose clock, and the clock its Forge stores read, is the returned manual
/// clock. It starts at a whole second, so the timestamps a test stores compare exactly. The JWT
/// runtimes, the login backoff and the rate limiter keep `base`'s system time source, so a
/// session signed in before the test moves the clock past a link lifetime stays valid.
pub async fn with_manual_clock(base: &AppState) -> (AppState, ManualClock) {
    let start = chrono::DateTime::from_timestamp(super::clock::wall_now().timestamp(), 0)
        .expect("the current second should be representable");
    let clock = ManualClock::new(start);
    let shared = aster_forge_db::clock::Clock::new(Arc::new(clock.clone()));
    let stores = super::preflight_forge_stores(base.writer_db(), shared.clone()).await;
    let state = super::rebuild_state(base, |parts| {
        parts.clock = shared;
        parts.forge_stores = stores;
    });
    (state, clock)
}

/// Runs `contended` on `state` while another instance on the same database holds `user_id`'s
/// account row, and releases it only once `contended` waits for that lock; `while_held` runs
/// just before the release (a test moves its clock or rewrites the row there). `PostgreSQL` and
/// `MySQL` only: `SQLite` has no row lock to wait on.
///
/// The holder runs on `peer`, a second instance with its own pool, so it never takes the one
/// connection `contended` needs; the probe reads through a connection of its own, keyed by the
/// session of `state`'s single-connection writer pool (Forge's `lock_wait`).
pub async fn while_account_row_held<F, H>(
    state: &AppState,
    peer: &AppState,
    user_id: i64,
    contended: F,
    while_held: H,
) -> F::Output
where
    F: std::future::Future,
    F::Output: std::fmt::Debug,
    H: AsyncFnOnce(aster_forge_db::transaction::TransactionRef<'_>),
{
    use aster_forge_db::lock_wait::{Session, wait_for_lock_waiter};

    let session = Session::of(state.writer_db())
        .await
        .expect("the contender's session should be read")
        .expect("PostgreSQL and MySQL have a session to observe");
    let holder = aster_forge_db::transaction::begin(peer.writer_db())
        .await
        .expect("the holder begins");
    aster_yggdrasil::db::repository::user_repo::lock_by_id(&holder, user_id)
        .await
        .expect("the holder locks the account row")
        .map(aster_forge_db::lock::Locked::into_row)
        .expect("the account exists");
    let observer = aster_yggdrasil::db::open_database(
        &state
            .config
            .database_config()
            .expect("the test database config"),
        &aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .expect("the observer should connect")
    .writer()
    .clone();
    let mut contended = Box::pin(contended);
    wait_for_lock_waiter(
        &observer,
        &[session],
        &mut contended,
        "the contended work waits for the account row lock",
    )
    .await;
    while_held(aster_forge_db::transaction::TransactionRef::new(&holder)).await;
    aster_forge_db::transaction::commit(holder)
        .await
        .expect("the holder releases the account row");
    let output = contended.await;
    observer.close().await.expect("the observer closes");
    output
}
