//! Forge's account kernel as Yggdrasil runs it: the account table, the sessions (panel pairs and
//! launcher bearer tokens), the password verifier with its login backoff, and the sign-in step for
//! an instance without second factors. Connected once at startup from the migrated database's
//! `ForgeReady`; a store that refuses (tables not verified, a session-extras key that does not
//! cascade, a signing key too short for its algorithm) refuses the start.

use std::sync::Arc;

use aster_forge_auth::accounts::{AccountStore, RegistrationWindow};
use aster_forge_auth::credentials::{
    CredentialVerifier, LoginBackoff, LoginBackoffPolicy, PasswordHashRuntime,
};
use aster_forge_auth::external::store::ExternalIdentityStore;
use aster_forge_auth::sessions::{SessionTokens, Sessions};
use aster_forge_auth::sign_in::NoSecondFactors;
use aster_forge_auth::tokens::{JwtDomain, JwtKey, JwtLeeway, JwtVerifier, TokenLifetimes};
use aster_forge_cache::CacheBackend;
use aster_forge_db::schema::{ForgeReady, ForgeStore as _};
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_forge_utils::time::TimeSource;
use aster_forge_validation::identity::username::UsernamePolicy;
use secrecy::ExposeSecret as _;

use crate::config::definitions::{
    AUTH_ACCESS_TOKEN_TTL_SECS, AUTH_REFRESH_TOKEN_TTL_SECS, AUTH_REGISTER_ACTIVATION_TTL_SECS,
};
use crate::config::{AuthConfig, JWT_AUDIENCE, JWT_ISSUER, RuntimeConfig};
use crate::errors::{AsterError, Result};

/// Yggdrasil's one username policy: 4 to 16 ASCII letters, digits, `-` and `_`. Registration,
/// the administrator's creation and the sign-in parse names with it.
pub const USERNAME_POLICY: UsernamePolicy = UsernamePolicy::ASCII_4_TO_16;

/// The login backoff's cache namespace.
const LOGIN_BACKOFF: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.login-backoff");

/// The account kernel's stores, cheap to clone (each is a handle).
#[derive(Clone, Debug)]
pub struct AccountKernel {
    accounts: AccountStore,
    sessions: Sessions,
    credentials: CredentialVerifier<UsernamePolicy>,
    hasher: PasswordHashRuntime,
    no_second_factors: NoSecondFactors,
    external_identities: ExternalIdentityStore,
}

/// What [`AccountKernel::connect`] reads besides the database.
pub struct AccountKernelInputs<'a> {
    /// The `[auth]` section: the token signing secret and the hash concurrency.
    pub auth: &'a AuthConfig,
    /// How long a registration waits for its activation, as stored when the process starts.
    pub registration_window: RegistrationWindow,
    /// Whether rate limiting is on (`rate_limit.enabled`): off disables the login backoff too.
    pub rate_limit_enabled: bool,
    /// The process's cache, where the login backoff counts failures.
    pub cache: Arc<dyn CacheBackend>,
    /// The process's one time source.
    pub time_source: Arc<dyn TimeSource>,
}

impl AccountKernel {
    /// Connects every store from `ready`.
    ///
    /// # Errors
    ///
    /// A configuration error naming the store that refused: the signing secret is unusable, a
    /// store's tables are not verified, an extras key into the sessions does not cascade, or the
    /// password hash workers failed to hash the verifier's dummy.
    pub async fn connect(ready: &ForgeReady, inputs: AccountKernelInputs<'_>) -> Result<Self> {
        let AccountKernelInputs {
            auth,
            registration_window,
            rate_limit_enabled,
            cache,
            time_source,
        } = inputs;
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
        Ok(Self {
            accounts,
            sessions,
            credentials,
            hasher,
            no_second_factors,
            external_identities,
        })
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
