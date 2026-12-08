//! Local password checks: every path that accepts a local password (web
//! login, Yggdrasil `authenticate` and `signout`, the external-auth password
//! link) goes through Forge's [`CredentialVerifier`](aster_forge_auth::CredentialVerifier)
//! installed in the auth runtimes.
//!
//! The verifier fixes the order: the identifier is parsed under
//! [`USERNAME_POLICY`](crate::config::auth_runtime::USERNAME_POLICY) (an
//! unparsable one is rejected without any lookup or hash), the login failure
//! backoff of the canonical identifier and the client source is checked, the
//! product's lookup runs, one hash is verified (a dummy made with the runtime
//! hash policy when there is no account), the backoff is checked again, and
//! only an accepted password hands the account back. Account state
//! (disabled, unactivated, banned) is checked by the caller afterwards, so it
//! is never observable without the password.
//!
//! The backoff is keyed by the canonical identifier together with the client
//! source (IPv4 address, or the IPv6 /64) resolved through the same
//! trusted-proxy rules as the per-IP limiter ([`client_source`]), so one
//! source failing against an identifier never delays the owner from another
//! source, and a spoofed `X-Forwarded-For` from an untrusted peer cannot pick
//! a bucket. Spraying one identifier from many sources is slowed per source
//! and bounded by the per-IP `auth` tier, the login captcha, the Yggdrasil
//! per-username token bucket and the cost of every hash.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use actix_web::HttpRequest;
use aster_forge_auth::{
    CredentialAccount, CredentialAttempt, CredentialError, CredentialOutcome, LoginBackoff,
    LoginBackoffPolicy,
};
use aster_forge_utils::time::TimeSource;
use aster_forge_validation::login::LoginIdentifier;
use aster_yggdrasil_model::entities::user;
use sea_orm::ConnectionTrait;

use crate::config::RateLimitConfig;
use crate::config::auth_runtime::LOGIN_BACKOFF_NAMESPACE;
use crate::db::repository::user_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{AppConfigRuntimeState, RuntimeConfigRuntimeState};

/// Outcome of a flow that checks a local password, when the check may be
/// refused by the login failure backoff.
#[derive(Debug)]
#[must_use]
pub enum CredentialCheck<T> {
    /// The password was accepted and the flow finished with `T`.
    Completed(T),
    /// The identifier and client source are backing off: nothing was looked
    /// up, hashed or recorded. Answer `429` with `Retry-After`; unknown
    /// identifiers back off exactly the same way.
    BackingOff {
        /// Whole seconds until the next attempt is admitted.
        retry_after_seconds: u64,
    },
}

/// A local account as the credential verifier sees it: the user row and the
/// stored login value the lookup matched.
pub struct LocalAccount {
    user: user::Model,
    login_key: String,
}

impl LocalAccount {
    /// An account found by `login_key`, the stored value the lookup matched
    /// (compared byte for byte with the identifier's canonical key).
    pub fn new(user: user::Model, login_key: String) -> Self {
        Self { user, login_key }
    }

    /// The user row.
    pub fn user(&self) -> &user::Model {
        &self.user
    }

    /// The user row, owned.
    pub fn into_user(self) -> user::Model {
        self.user
    }
}

impl CredentialAccount for LocalAccount {
    fn login_key(&self) -> &str {
        &self.login_key
    }

    fn password_hash(&self) -> Option<&str> {
        Some(&self.user.password_hash)
    }
}

/// The login failure backoff of this deployment: Forge's default schedule
/// (from 3 failures in 15 minutes, 2 s doubling to 60 s) on the shared cache,
/// reading the process's one `time_source`, or a disabled one when
/// `rate_limit.enabled` is off.
pub fn login_backoff(
    rate_limit: &RateLimitConfig,
    cache: Arc<dyn aster_forge_cache::CacheBackend>,
    time_source: Arc<dyn TimeSource>,
) -> LoginBackoff {
    if !rate_limit.enabled {
        return LoginBackoff::disabled();
    }
    LoginBackoff::new(
        cache,
        LOGIN_BACKOFF_NAMESPACE.as_str(),
        LoginBackoffPolicy::default(),
        time_source,
    )
}

/// The client address the backoff buckets an attempt under: the request's
/// client IP through the configured trusted proxies, exactly as the per-IP
/// limiter resolves it (`X-Forwarded-For` counts only from a trusted peer).
/// A request without a peer address uses the limiter's localhost bucket.
pub fn client_source<S: AppConfigRuntimeState>(state: &S, req: &HttpRequest) -> IpAddr {
    req.peer_addr()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |peer| {
            aster_forge_middleware::actix::client_ip::real_ip_from_headers(
                req.headers(),
                peer.ip(),
                &state.config().network_trust.trusted_proxies,
            )
        })
}

/// The login identifier `input` names under the product's username policy, as
/// the credential verifier parses it, including its length limit; `None` when
/// it can name no account. Limits on a login name key on this value, never on
/// their own normalization.
pub fn parse_identifier(input: &str) -> Option<LoginIdentifier> {
    // A length beyond `u32` is over every limit Forge allows.
    let limit = aster_forge_auth::DEFAULT_MAX_IDENTIFIER_BYTES.get();
    if u32::try_from(input.len()).map_or(true, |length| length > limit) {
        return None;
    }
    LoginIdentifier::parse(input, &crate::config::auth_runtime::USERNAME_POLICY).ok()
}

/// Finds the account an identifier names: by username for a username, by
/// confirmed email for an address. The login key is the stored column value,
/// so a collation that matches more spellings never reaches another bucket.
pub async fn find_local_account<C: ConnectionTrait>(
    db: &C,
    identifier: &LoginIdentifier,
) -> Result<Option<LocalAccount>> {
    let user = user_repo::find_by_login_identifier(db, identifier).await?;
    Ok(user.map(|user| {
        let login_key = match identifier {
            LoginIdentifier::Username(_) => user.username.clone(),
            LoginIdentifier::Email(_) => user.email.clone(),
        };
        LocalAccount::new(user, login_key)
    }))
}

/// Checks one submitted credential through the installed verifier; `lookup`
/// finds the account for the parsed identifier and runs only when the
/// backoff admits the attempt.
///
/// # Errors
/// The lookup's own error, or an internal error when the hash worker failed.
/// Rejections and backoffs are outcomes, not errors.
pub async fn verify<S, A, L, F>(
    state: &S,
    identifier: &str,
    password: &str,
    source: IpAddr,
    lookup: L,
) -> Result<CredentialOutcome<A, LoginIdentifier>>
where
    S: RuntimeConfigRuntimeState,
    A: CredentialAccount,
    L: FnOnce(&LoginIdentifier) -> F,
    F: Future<Output = Result<Option<A>>>,
{
    let runtimes = state.runtime_config().auth_runtimes()?;
    runtimes
        .credential_verifier()
        .verify(
            CredentialAttempt {
                identifier,
                password,
                source,
            },
            lookup,
        )
        .await
        .map_err(|error| match error {
            CredentialError::Lookup(error) => error,
            CredentialError::PasswordWork(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "password verification could not run"
                );
                AsterError::internal_error("credential verification failed")
            }
        })
}

#[cfg(test)]
mod tests;
