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

use std::sync::Arc;

use aster_forge_audit::AuditLogStore;
use aster_forge_auth::accounts::{AccountStore, RegistrationWindow};
use aster_forge_auth::credentials::{
    CredentialVerifier, LoginBackoff, LoginBackoffPolicy, PasswordHashRuntime,
};
use aster_forge_auth::external::sign_in::{ExternalFlows, ExternalStores};
use aster_forge_auth::external::store::ExternalIdentityStore;
use aster_forge_auth::flows::{AccountFlows, DeferredMailWorker, FlowStores, SecondFactors};
use aster_forge_auth::sessions::{SessionTokens, Sessions};
use aster_forge_auth::sign_in::NoSecondFactors;
use aster_forge_auth::tokens::{JwtDomain, JwtKey, JwtLeeway, JwtVerifier, TokenLifetimes};
use aster_forge_auth::verification::{CooldownKey, TokenKeys};
use aster_forge_cache::CacheBackend;
use aster_forge_crypto::MasterKey;
use aster_forge_db::schema::{ForgeReady, ForgeStore as _};
use aster_forge_tasks::{BackgroundTaskComponent, BackgroundTasks, TaskWakeup};
use aster_forge_utils::id::RuntimeId;
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_forge_utils::time::TimeSource;
use aster_forge_validation::identity::username::UsernamePolicy;
use secrecy::ExposeSecret as _;

use crate::components::ACCOUNT_FLOWS_COMPONENT;
use crate::config::auth_runtime::{
    AUTH_ACCESS_TOKEN_TTL_SECS, AUTH_REFRESH_TOKEN_TTL_SECS, AUTH_REGISTER_ACTIVATION_TTL_SECS,
};
use crate::config::{AuthConfig, JWT_AUDIENCE, JWT_ISSUER, RuntimeConfig};
use crate::errors::{AsterError, Result};
use crate::services::auth::local::flow_policy;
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

/// The account kernel's stores, cheap to clone (each is a handle).
// TODO(forge-708): derive `Debug` again once Forge's `ExternalFlows`/`ExternalStores` have it.
#[derive(Clone)]
pub struct AccountKernel {
    accounts: AccountStore,
    sessions: Sessions,
    credentials: CredentialVerifier<UsernamePolicy>,
    hasher: PasswordHashRuntime,
    no_second_factors: NoSecondFactors,
    external_identities: ExternalIdentityStore,
    flows: Flows,
    external_stores: ExternalStores,
    external: External,
}

/// What [`AccountKernel::connect`] reads besides the database.
pub struct AccountKernelInputs<'a> {
    /// The `[auth]` section: the token signing secret and the hash concurrency.
    pub auth: &'a AuthConfig,
    /// The master key (`secrets.master_key`) the flows' link and allowance keys derive from.
    pub master_key: &'a MasterKey,
    /// The runtime settings: the registration window as stored when the process starts, the
    /// flows' policy, and what the hooks read per call.
    pub runtime_config: &'a Arc<RuntimeConfig>,
    /// The process's runtime id, the mail outbox store's.
    pub runtime_id: RuntimeId,
    /// The audit store the process's `AuditWriter` was built on.
    pub audit_store: &'a AuditLogStore,
    /// The wakeup of the process's mail outbox consumer: a delivery notifies it.
    pub mail_wakeup: TaskWakeup,
    /// Whether rate limiting is on (`rate_limit.enabled`): off disables the login backoff too.
    pub rate_limit_enabled: bool,
    /// The process's cache, where the login backoff counts failures.
    pub cache: Arc<dyn CacheBackend>,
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
    /// password hash workers failed to hash the verifier's dummy, or a stored registration window
    /// or flow setting does not parse.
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
            rate_limit_enabled,
            cache,
            time_source,
        } = inputs;
        let registration_window = registration_window(runtime_config)?;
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
        let accounts = AccountStore::connect(ready, registration_window).map_err(|error| {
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
        let backoff = if rate_limit_enabled {
            LoginBackoff::new(
                cache,
                LOGIN_BACKOFF,
                LoginBackoffPolicy::default(),
                time_source,
            )
        } else {
            LoginBackoff::disabled()
        };
        let hasher = PasswordHashRuntime::new(auth.password_hash_max_concurrency);
        let credentials = CredentialVerifier::new(hasher.clone(), backoff, USERNAME_POLICY)
            .await
            .map_err(|error| {
                AsterError::config_error(format!("the password verifier refused to start: {error}"))
            })?;
        let stores = FlowStores::connect(
            ready,
            registration_window,
            TokenKeys::derive(master_key),
            CooldownKey::derive(master_key),
            runtime_id,
            audit_store,
            SecondFactors::None(no_second_factors.clone()),
        )
        .map_err(|error| {
            AsterError::config_error(format!("the account flows refused to start: {error}"))
        })?;
        let hooks = YggdrasilAccountHooks::new(
            accounts.clone(),
            external_identities.clone(),
            Arc::clone(runtime_config),
        );
        let (flows, worker) =
            AccountFlows::new(stores, credentials.clone(), hooks, policy, mail_wakeup);
        let external_stores = ExternalStores::connect(ready).map_err(|error| {
            AsterError::config_error(format!("the external sign-in refused to start: {error}"))
        })?;
        let external = ExternalFlows::new(external_stores.clone(), flows.clone());
        Ok((
            Self {
                accounts,
                sessions,
                credentials,
                hasher,
                no_second_factors,
                external_identities,
                flows,
                external_stores,
                external,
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

    /// The password hash workers the verifier runs on, for a rehash after a sign-in.
    #[must_use]
    pub const fn hasher(&self) -> &PasswordHashRuntime {
        &self.hasher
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

/// The registration window the account store starts with: the stored activation link lifetime.
/// The setting is restart-only and bounded as Forge's window is, so startup has already refused
/// an out-of-range stored value, naming the key.
///
/// # Errors
///
/// A configuration error when the stored value no longer parses.
pub fn registration_window(runtime_config: &RuntimeConfig) -> Result<RegistrationWindow> {
    AUTH_REGISTER_ACTIVATION_TTL_SECS
        .read(&**runtime_config.values())
        .map_err(|error| {
            AsterError::config_error(format!("auth_register_activation_ttl_secs: {error}"))
        })
}
