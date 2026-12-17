//! Forge's account kernel as Yggdrasil runs it: the account table, the sessions (panel pairs and
//! launcher bearer tokens), the password verifier with its login backoff, the sign-in step for
//! an instance without second factors, and the account flows that mail (registration,
//! activation, reset, email change, administration, deletion) with Yggdrasil's hooks, and the
//! external sign-in flows on top of them. Connected once at startup from the migrated database's
//! `ForgeReady`; a store that refuses (tables not verified, a session-extras key that does not
//! cascade, a signing key too short for its algorithm, a stored flow setting that does not parse)
//! refuses the start.
//!
//! The flows' worker ([`FlowWorker`]) is handed out once by [`AccountKernel::connect`] and runs as
//! the [`ACCOUNT_FLOWS_COMPONENT`] of every role ([`flow_worker_component`]); until it runs, mail
//! requests are refused as "worker stopped".
//!
//! A browser's session transport (cookies, CSRF and source checks) is Forge's
//! ([`AccountKernel::browser`]): Yggdrasil only copies the request's headers in and the answer's
//! `Set-Cookie` out.

use std::sync::Arc;

use aster_forge_audit::AuditLogStore;
use aster_forge_auth::accounts::AccountStore;
use aster_forge_auth::browser::BrowserSessions;
use aster_forge_auth::cookies::CookiePrefix;
use aster_forge_auth::credentials::{
    AttemptBucket, CredentialVerifier, DEFAULT_LOGIN_BACKOFF_INITIAL_DELAY,
    DEFAULT_LOGIN_BACKOFF_MAX_DELAY, DEFAULT_LOGIN_BACKOFF_THRESHOLD, DEFAULT_LOGIN_BACKOFF_WINDOW,
    LoginBackoff, LoginBackoffPolicy, PasswordHashRuntime,
};
use aster_forge_auth::external::sign_in::{ExternalFlows, ExternalStores};
use aster_forge_auth::external::store::ExternalIdentityStore;
use aster_forge_auth::flows::{AccountFlows, DeferredMailWorker, FlowStores, SecondFactors};
use aster_forge_auth::sessions::{SessionTokens, Sessions};
use aster_forge_auth::sign_in::NoSecondFactors;
use aster_forge_auth::tokens::{JwtDomain, JwtKey, JwtLeeway, JwtVerifier, TokenLifetimes};
use aster_forge_auth::verification::{CooldownKey, TokenKeys};
use aster_forge_cache::{CacheBackend, GcraFallback, GcraLimiter};
use aster_forge_crypto::MasterKey;
use aster_forge_db::schema::{ForgeReady, ForgeStore as _};
use aster_forge_tasks::{BackgroundTaskComponent, BackgroundTasks, TaskQueue, TaskWakeup};
use aster_forge_utils::id::RuntimeId;
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_forge_utils::time::TimeSource;
use aster_forge_validation::identity::username::UsernamePolicy;
use secrecy::ExposeSecret as _;

use crate::components::ACCOUNT_FLOWS_COMPONENT;
use crate::config::auth_runtime::{AUTH_ACCESS_TOKEN_TTL_SECS, AUTH_REFRESH_TOKEN_TTL_SECS};
use crate::config::{AuthConfig, JWT_AUDIENCE, JWT_ISSUER, RateLimitConfig, RuntimeConfig};
use crate::errors::{AsterError, Result};
use crate::services::auth::local::flow_policy;
use crate::services::commit_effects::EffectHandles;
use crate::services::user::account_hooks::YggdrasilAccountHooks;

/// Yggdrasil's one username policy: 4 to 16 ASCII letters, digits, `-` and `_`. Registration,
/// the administrator's creation and the sign-in parse names with it.
pub const USERNAME_POLICY: UsernamePolicy = UsernamePolicy::ASCII_4_TO_16;

/// The account flows with Yggdrasil's hooks.
pub type Flows = AccountFlows<YggdrasilAccountHooks>;

/// The external sign-in flows over [`Flows`]: provider sign-ins, the mail step and the link page.
pub type External = ExternalFlows<YggdrasilAccountHooks>;

/// The flows' one worker: it delivers what the flows queue (resets, activation mails).
pub type FlowWorker = DeferredMailWorker<YggdrasilAccountHooks>;

/// The login backoff's cache namespace.
const LOGIN_BACKOFF: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.login-backoff");

/// The prefix of the browser session's cookies (`[__Host-]ygg-access`, `-refresh`, `-csrf`).
const COOKIE_PREFIX: &str = "ygg";

/// The account kernel's stores, cheap to clone (each is a handle).
#[derive(Clone, Debug)]
pub struct AccountKernel {
    accounts: AccountStore,
    sessions: Sessions,
    credentials: CredentialVerifier<UsernamePolicy>,
    no_second_factors: NoSecondFactors,
    external_identities: ExternalIdentityStore,
    flows: Flows,
    external_stores: ExternalStores,
    external: External,
    cookie_prefix: CookiePrefix,
}

/// What [`AccountKernel::connect`] reads besides the database.
pub struct AccountKernelInputs<'a> {
    /// The `[auth]` section: the token signing secret and the hash concurrency.
    pub auth: &'a AuthConfig,
    /// The master key (`secrets.master_key`) the flows' link and allowance keys derive from.
    pub master_key: &'a MasterKey,
    /// The runtime settings: the flows' policy and what the hooks read per call.
    pub runtime_config: &'a Arc<RuntimeConfig>,
    /// The process's runtime id, the mail outbox store's.
    pub runtime_id: RuntimeId,
    /// The audit store the process's `AuditWriter` was built on.
    pub audit_store: &'a AuditLogStore,
    /// The wakeup of the process's mail outbox consumer: a delivery notifies it.
    pub mail_wakeup: TaskWakeup,
    /// The `[rate_limit]` section: off disables the login backoff too; on, its `auth` tier is
    /// every identifier's attempt bucket.
    pub rate_limit: &'a RateLimitConfig,
    /// The process's cache, where the login backoff counts failures.
    pub cache: Arc<dyn CacheBackend>,
    /// The process's one rate limiter, on the same cache: the identifiers' attempt buckets.
    pub rate_limiter: GcraLimiter,
    /// The process's task queue: an account deletion queues Forge's account purge in it.
    pub tasks: TaskQueue,
    /// What the account purge's effects run against after its batch commits (caches, the
    /// writer, texture and avatar storage).
    pub purge_effects: EffectHandles,
    /// The process's one time source.
    pub time_source: Arc<dyn TimeSource>,
}

impl AccountKernel {
    /// Connects every store from `ready`, and the flows with their worker, which the caller runs
    /// at once ([`flow_worker_component`]).
    ///
    /// # Errors
    ///
    /// A configuration error naming the store that refused: the signing secret is unusable, a
    /// store's tables are not verified, an extras key into the sessions does not cascade, the
    /// password hash workers failed to hash the verifier's dummy, or a stored flow setting does
    /// not parse.
    pub async fn connect(
        ready: &ForgeReady,
        inputs: AccountKernelInputs<'_>,
    ) -> Result<(Self, FlowWorker)> {
        let AccountKernelInputs {
            auth,
            master_key,
            runtime_config,
            runtime_id,
            audit_store,
            mail_wakeup,
            rate_limit,
            cache,
            rate_limiter,
            tasks,
            purge_effects,
            time_source,
        } = inputs;
        let cookie_prefix = CookiePrefix::new(COOKIE_PREFIX).map_err(|error| {
            AsterError::config_error(format!("the session cookie prefix is invalid: {error}"))
        })?;
        let policy = flow_policy(runtime_config.values())?;
        let key = JwtKey::hmac(auth.jwt_secret.expose_secret().as_bytes()).map_err(|error| {
            AsterError::config_error(format!("auth.jwt_secret cannot sign tokens: {error}"))
        })?;
        let domain = JwtDomain::new(JWT_ISSUER, JWT_AUDIENCE).map_err(|error| {
            AsterError::config_error(format!("the token domain is invalid: {error}"))
        })?;
        let verifier = JwtVerifier::new(
            key,
            domain,
            JwtLeeway::secs::<0>(),
            Arc::clone(&time_source),
        );
        let tokens = SessionTokens::new(verifier).map_err(|error| {
            AsterError::config_error(format!("auth.jwt_secret is too short: {error}"))
        })?;
        let sessions = Sessions::connect(ready, tokens).await.map_err(|error| {
            AsterError::config_error(format!("the session store refused to start: {error}"))
        })?;
        let accounts = AccountStore::connect(ready, ()).map_err(|error| {
            AsterError::config_error(format!("the account store refused to start: {error}"))
        })?;
        let external_identities = ExternalIdentityStore::connect(ready, ()).map_err(|error| {
            AsterError::config_error(format!(
                "the external identity store refused to start: {error}"
            ))
        })?;
        let no_second_factors = NoSecondFactors::connect(ready).await.map_err(|error| {
            AsterError::config_error(format!("the sign-in step refused to start: {error}"))
        })?;
        let backoff = if rate_limit.enabled {
            // Today's schedule (3 failures in 15 minutes, then 2 s doubling to 60 s) and the
            // `auth` tier per identifier. A Redis outage decides on each instance's own bucket:
            // availability first, as every Yggdrasil rate limit.
            let policy = LoginBackoffPolicy::new(
                DEFAULT_LOGIN_BACKOFF_THRESHOLD,
                DEFAULT_LOGIN_BACKOFF_WINDOW,
                DEFAULT_LOGIN_BACKOFF_INITIAL_DELAY,
                DEFAULT_LOGIN_BACKOFF_MAX_DELAY,
                AttemptBucket {
                    limit: rate_limit.auth,
                    fallback: GcraFallback::Local,
                },
            )
            .map_err(|error| {
                AsterError::config_error(format!("the login backoff policy is invalid: {error}"))
            })?;
            LoginBackoff::new(cache, rate_limiter, LOGIN_BACKOFF, policy, time_source)
        } else {
            LoginBackoff::disabled()
        };
        let hasher = PasswordHashRuntime::new(auth.password_hash_max_concurrency);
        let credentials = CredentialVerifier::new(hasher, backoff, USERNAME_POLICY)
            .await
            .map_err(|error| {
                AsterError::config_error(format!("the password verifier refused to start: {error}"))
            })?;
        let stores = FlowStores::connect(
            ready,
            TokenKeys::derive(master_key),
            CooldownKey::derive(master_key),
            runtime_id,
            audit_store,
            SecondFactors::None(no_second_factors.clone()),
        )
        .map_err(|error| {
            AsterError::config_error(format!("the account flows refused to start: {error}"))
        })?;
        let hooks =
            YggdrasilAccountHooks::new(accounts.clone(), Arc::clone(runtime_config), purge_effects);
        let (flows, worker) = AccountFlows::new(
            stores,
            credentials.clone(),
            hooks,
            policy,
            mail_wakeup,
            tasks,
        );
        let external_stores = ExternalStores::connect(ready).map_err(|error| {
            AsterError::config_error(format!("the external sign-in refused to start: {error}"))
        })?;
        let external = ExternalFlows::new(external_stores.clone(), flows.clone());
        Ok((
            Self {
                accounts,
                sessions,
                credentials,
                no_second_factors,
                external_identities,
                flows,
                external_stores,
                external,
                cookie_prefix,
            },
            worker,
        ))
    }

    /// The identities linked through external sign-in providers.
    #[must_use]
    pub const fn external_identities(&self) -> &ExternalIdentityStore {
        &self.external_identities
    }

    /// The account table.
    #[must_use]
    pub const fn accounts(&self) -> &AccountStore {
        &self.accounts
    }

    /// The sessions: panel pairs and launcher bearer tokens.
    #[must_use]
    pub const fn sessions(&self) -> &Sessions {
        &self.sessions
    }

    /// The password verifier, with the login backoff.
    #[must_use]
    pub const fn credentials(&self) -> &CredentialVerifier<UsernamePolicy> {
        &self.credentials
    }

    /// The browser session transport over [`Self::sessions`], trusting the public origins as
    /// configured now: built per request, so a changed `public_site_url` applies to the next one.
    #[must_use]
    pub fn browser(&self, runtime_config: &RuntimeConfig) -> BrowserSessions {
        BrowserSessions::new(
            self.sessions.clone(),
            (*runtime_config.public_site_origins()).clone(),
            self.cookie_prefix,
        )
    }

    /// The sign-in step of an instance without second factors.
    #[must_use]
    pub const fn no_second_factors(&self) -> &NoSecondFactors {
        &self.no_second_factors
    }

    /// The account flows that mail, with Yggdrasil's hooks.
    #[must_use]
    pub const fn flows(&self) -> &Flows {
        &self.flows
    }

    /// The external sign-in flows.
    #[must_use]
    pub const fn external(&self) -> &External {
        &self.external
    }

    /// The external sign-in's own stores, for the periodic removal of expired sign-ins.
    #[must_use]
    pub const fn external_stores(&self) -> &ExternalStores {
        &self.external_stores
    }

    /// Hands the flows the policy the settings give now, after the runtime settings changed (a
    /// reload, an administrator's write). A stored value that no longer parses keeps the policy
    /// in force, with a WARN: startup and every write checked the values, so it is a row changed
    /// behind the store.
    pub fn refresh_flow_policy(&self, runtime_config: &RuntimeConfig) {
        match flow_policy(runtime_config.values()) {
            Ok(policy) => self.flows.set_policy(policy),
            Err(error) => tracing::warn!(
                error = %error,
                "the account flow settings no longer parse; the flows keep their policy"
            ),
        }
    }
}

/// The flows' worker as a runtime component: it delivers until the component stops, then
/// delivers what is still queued and ends. Every role runs it: an idle worker costs nothing, and
/// the database's shutdown order stays one list per task flag.
pub fn flow_worker_component(worker: FlowWorker) -> BackgroundTaskComponent {
    BackgroundTaskComponent::new(ACCOUNT_FLOWS_COMPONENT).spawn(move |stop| {
        let mut tasks = BackgroundTasks::with_shutdown_token(stop);
        let shutdown = tasks.shutdown_token();
        tasks.push(worker.run(shutdown.cancelled_owned()));
        tasks
    })
}

/// The session token lifetimes as stored now. Read at every issue and refresh, so a change of
/// `auth_access_token_ttl_secs` or `auth_refresh_token_ttl_secs` applies to the next token.
///
/// # Errors
///
/// An internal error when a stored value no longer parses (startup checked every one).
pub fn token_lifetimes(runtime_config: &RuntimeConfig) -> Result<TokenLifetimes> {
    let values = &**runtime_config.values();
    let read_error = |error: aster_forge_config::system::ConfigReadError| {
        AsterError::internal_error(format!("token lifetime setting: {error}"))
    };
    Ok(TokenLifetimes {
        access: AUTH_ACCESS_TOKEN_TTL_SECS
            .read(values)
            .map_err(read_error)?,
        refresh: AUTH_REFRESH_TOKEN_TTL_SECS
            .read(values)
            .map_err(read_error)?,
    })
}
