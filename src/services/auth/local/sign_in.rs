//! Panel sign-in on Forge's account kernel: a first factor (a password through the
//! `CredentialVerifier`, or a passkey) completes through the sign-in step without second factors
//! and issues a session in Forge's session table, with Yggdrasil's extras (address, user agent)
//! written in the same transaction. Refresh rotates on the session row; signing out revokes it.
//!
//! The answers are Forge's: an unknown name, a wrong password, a disabled account and one awaiting
//! activation all get the one "invalid credentials" answer; only a backoff is distinguishable.

use std::net::IpAddr;

use actix_web::HttpRequest;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::Account;
use aster_forge_auth::credentials::{CredentialAttempt, CredentialError, CredentialOutcome};
use aster_forge_auth::sessions::{
    AccessReviewProof, IssuedSession, PasswordChangeProof, Recency, Refresh, SessionKind,
    SessionLock, SessionProof, SessionProofError,
};
use aster_forge_auth::sign_in::{FirstFactor, SecondFactorInput, SignInLock};
use aster_forge_auth::stage::{Flow, Mfa};
use aster_forge_auth::tokens::{AuthTokenPair, Restriction, TokenLifetimes};
use aster_forge_db::transaction::with_transaction;
use aster_forge_validation::identity::login::LoginIdentifier;

use super::session::{AuthTokenBundle, AuthTokenStatus};
use super::shared::auth_user_info;
use crate::db::repository::auth_session_extra_repo::{self, SessionClient};
use crate::db::repository::{account_profile_repo, passkey_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::runtime::accounts::token_lifetimes;
use crate::services::ops::audit;
use crate::services::user::account::AccountUser;

/// What a password sign-in ended with.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one outcome per request, moved straight into the response"
)]
pub enum PasswordSignIn {
    /// Signed in: a new session.
    SignedIn(AuthTokenBundle),
    /// The name and client address are backing off; nothing was checked. Answer 429.
    Backoff {
        /// Whole seconds until the next attempt is admitted, for `Retry-After`.
        retry_after_seconds: u64,
    },
}

/// The client a request comes from, for the session's extras and the backoff's bucket.
pub(crate) struct RequestClient {
    address: Option<IpAddr>,
    user_agent: Option<String>,
}

impl RequestClient {
    /// The client of `req`: its address through the trusted proxies, and its user agent.
    pub(crate) fn of<S: SharedRuntimeState>(state: &S, req: &HttpRequest) -> Self {
        Self {
            address: aster_forge_middleware::client_ip::actix::client_ip(
                req,
                &state.config().network_trust.trusted_proxies,
            ),
            user_agent: super::user_agent(req),
        }
    }

    /// The login backoff's source: the client address.
    ///
    /// The address is missing only on a connection without a peer address. Yggdrasil listens
    /// on TCP only, where every connection has one, so only a request built without a peer
    /// (a test request) gets here without it.
    ///
    /// # Errors
    ///
    /// An internal error without a client address: there is no backoff bucket to count the
    /// attempt in, so no password is checked.
    pub(crate) fn backoff_source(&self) -> Result<IpAddr> {
        self.address.ok_or_else(|| {
            AsterError::internal_error("the connection has no client address for the login backoff")
        })
    }

    /// The client address, as the session's extras store it.
    pub(crate) fn address(&self) -> Option<IpAddr> {
        self.address
    }

    /// The user agent, as the session's extras store it.
    pub(crate) fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }
}

/// What a first factor relied on that the account's lock must find again before the session is
/// issued.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FactorRecheck {
    /// Nothing besides the account (a password: Forge's lock checks the version it was read at).
    Nothing,
    /// The passkey that signed: removing a passkey ends no session, so its row is read again.
    Passkey {
        /// The passkey row.
        passkey_id: i64,
    },
}

impl FactorRecheck {
    /// Whether what the factor relied on is still there, read in the sign-in's transaction.
    async fn holds<C: sea_orm::ConnectionTrait>(self, txn: &C) -> Result<bool> {
        match self {
            Self::Nothing => Ok(true),
            Self::Passkey { passkey_id } => {
                Ok(passkey_repo::find_by_id(txn, passkey_id).await?.is_some())
            }
        }
    }
}

/// Signs in with a username (or address) and password, and issues a panel session.
///
/// # Errors
///
/// [`AsterError::auth_invalid_credentials`] for every refusal, and the database or hash
/// worker's error.
pub async fn sign_in_with_password<S: SharedRuntimeState>(
    state: &S,
    identifier: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<PasswordSignIn> {
    let kernel = state.accounts();
    let client = RequestClient::of(state, req);
    let outcome = kernel
        .credentials()
        .verify(
            CredentialAttempt {
                identifier,
                password,
                source: client.backoff_source()?,
            },
            |identifier: &LoginIdentifier| {
                let identifier = identifier.clone();
                let (accounts, db) = (kernel.accounts().clone(), state.writer_db().clone());
                async move { accounts.find_login_in(&db, &identifier).await }
            },
        )
        .await
        .map_err(credential_error)?;
    let verified = match outcome {
        CredentialOutcome::Accepted(verified) => verified,
        CredentialOutcome::Rejected(rejection) => {
            tracing::debug!(
                reason = rejection.reason().as_str(),
                "password sign-in refused"
            );
            return Err(AsterError::auth_invalid_credentials("invalid credentials"));
        }
        CredentialOutcome::Backoff {
            retry_after_seconds,
        } => {
            return Ok(PasswordSignIn::Backoff {
                retry_after_seconds,
            });
        }
    };
    let Some(bundle) = issue_panel_session(
        state,
        &FirstFactor::password(&verified),
        FactorRecheck::Nothing,
        &client,
    )
    .await?
    else {
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    };
    if verified.needs_rehash() {
        rehash_after_sign_in(state, &verified, password).await;
    }
    let audit_ctx = audit::AuditContext::from_request(state, req, bundle.user.id);
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserLogin,
        audit::AuditEntityType::AuthSession,
        None,
        Some(&bundle.user.username),
        audit::details(audit::LoginAuditDetails { identifier }),
    )
    .await;
    Ok(PasswordSignIn::SignedIn(bundle))
}

/// Completes a first factor without a second one and issues a panel session in one transaction,
/// with the session's extras: `None` when the account may not sign in (gone, disabled, awaiting
/// activation, its sessions ended after the factor passed). The password and passkey sign-ins
/// both end here; `recheck` names what the factor relied on that must still be there under the
/// account's lock.
///
/// # Errors
///
/// The store's or the repository's database error.
pub(crate) async fn issue_panel_session<S: SharedRuntimeState>(
    state: &S,
    factor: &FirstFactor,
    recheck: FactorRecheck,
    client: &RequestClient,
) -> Result<Option<AuthTokenBundle>> {
    let kernel = state.accounts();
    let lifetimes = token_lifetimes(state.runtime_config())?;
    let address = client.address.map(|address| address.to_string());
    let issued = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Option<IssuedSession>> {
            let SignInLock::Pending(pending) =
                kernel.accounts().lock_first_factor(auth, factor).await?
            else {
                return Ok(None);
            };
            let pending = pending.advance::<Flow>();
            if !recheck.holds(&pending.auth().transaction()).await? {
                return Ok(None);
            }
            let Some(signed_in) = kernel
                .no_second_factors()
                .sign_in(pending.advance::<Mfa>(), SecondFactorInput::None)
                .await?
            else {
                return Ok(None);
            };
            let (held, issued) = kernel.sessions().issue_in(signed_in, lifetimes).await?;
            auth_session_extra_repo::create(
                &held.auth().transaction(),
                issued.session().as_str(),
                &SessionClient {
                    user_agent: client.user_agent.as_deref(),
                    ip_address: address.as_deref(),
                },
                held.locked_at(),
            )
            .await?;
            Ok(Some(issued))
        },
    )
    .await?;
    let Some(issued) = issued else {
        return Ok(None);
    };
    bundle(state, issued.into_tokens(), lifetimes)
        .await
        .map(Some)
}

/// Rotates a refresh token into a new pair on the same session, and records the refresh on the
/// session's extras.
///
/// # Errors
///
/// [`AsterError::auth_token_invalid`] when Forge refused it (the client signs in again), and the
/// database error.
pub async fn refresh<S: SharedRuntimeState>(
    state: &S,
    refresh_token: &str,
    req: &HttpRequest,
) -> Result<AuthTokenBundle> {
    let kernel = state.accounts();
    let lifetimes = token_lifetimes(state.runtime_config())?;
    let issued = match kernel.sessions().refresh(refresh_token, lifetimes).await? {
        Refresh::Rotated(issued) => issued,
        Refresh::Refused(refusal) => {
            tracing::debug!(refusal = ?refusal, "refresh refused");
            return Err(AsterError::auth_token_invalid(
                "refresh token is no longer valid",
            ));
        }
    };
    let session = issued.session().clone();
    let client = RequestClient::of(state, req);
    let address = client.address.map(|address| address.to_string());
    auth_session_extra_repo::touch(
        state.writer_db(),
        session.as_str(),
        &SessionClient {
            user_agent: client.user_agent.as_deref(),
            ip_address: address.as_deref(),
        },
        chrono::Utc::now(),
    )
    .await?;
    let bundle = bundle(state, issued.into_tokens(), lifetimes).await?;
    let audit_ctx = audit::AuditContext::from_request(state, req, bundle.user.id);
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserRefreshToken,
        audit::AuditEntityType::AuthSession,
        None,
        Some(&bundle.user.username),
        None,
    )
    .await;
    Ok(bundle)
}

/// Signs the request's session out, whatever its restriction: its row is revoked, and its
/// tokens stop at their next use. Returns whether a live session was signed out; a request
/// without one has nothing to end.
///
/// # Errors
///
/// The store's database error.
pub async fn sign_out<S: SharedRuntimeState>(
    state: &S,
    access_token: &str,
    req: &HttpRequest,
) -> Result<bool> {
    let Some(live) = state.accounts().sessions().live(access_token).await? else {
        return Ok(false);
    };
    // Each restriction makes the one proof that accepts it.
    let signed_out = match live.restriction() {
        Restriction::None => sign_out_with(state, &SessionProof::new(&live)).await?,
        Restriction::MustChangePassword => {
            sign_out_with(state, &PasswordChangeProof::new(&live)).await?
        }
        Restriction::ReviewAccess => sign_out_with(state, &AccessReviewProof::new(&live)).await?,
    };
    if signed_out {
        let account = live.account();
        let audit_ctx = audit::AuditContext::from_request(state, req, account.id().get());
        audit::log(
            state,
            &audit_ctx,
            audit::AuditAction::UserLogout,
            audit::AuditEntityType::AuthSession,
            None,
            Some(account.username()),
            None,
        )
        .await;
    }
    Ok(signed_out)
}

/// Revokes the session `proof` proves, under the account's lock.
async fn sign_out_with<S: SharedRuntimeState, P: SessionKind>(
    state: &S,
    proof: &std::result::Result<P, SessionProofError>,
) -> Result<bool> {
    let Ok(proof) = proof else {
        return Ok(false);
    };
    let kernel = state.accounts();
    with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<bool> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, proof, Recency::Any)
                .await?
            else {
                return Ok(false);
            };
            Ok(kernel.sessions().sign_out_in(&held).await?)
        },
    )
    .await
}

/// The account with its profile row, read after the sign-in committed.
async fn account_user<S: SharedRuntimeState>(state: &S, account: Account) -> Result<AccountUser> {
    let profile = account_profile_repo::find_by_id(state.writer_db(), account.id().get())
        .await?
        .ok_or_else(|| {
            AsterError::internal_error(format!(
                "account #{} has no profile row",
                account.id().get()
            ))
        })?;
    AccountUser::new(account, profile)
}

/// The client's bundle of a new or rotated pair: the session as Forge reads it for the new access
/// token (its account and restriction), with the profile row.
pub(crate) async fn bundle<S: SharedRuntimeState>(
    state: &S,
    tokens: AuthTokenPair,
    lifetimes: TokenLifetimes,
) -> Result<AuthTokenBundle> {
    let live = state
        .accounts()
        .sessions()
        .live(&tokens.access_token)
        .await?
        .ok_or_else(|| AsterError::auth_token_invalid("the session ended"))?;
    let status = match live.restriction() {
        Restriction::None => AuthTokenStatus::Authenticated,
        Restriction::MustChangePassword => AuthTokenStatus::PasswordChangeRequired,
        Restriction::ReviewAccess => AuthTokenStatus::AccessReviewRequired,
    };
    let user = account_user(state, live.account().clone()).await?;
    Ok(AuthTokenBundle {
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        expires_in: lifetimes.access.as_secs(),
        refresh_expires_in: lifetimes.refresh.as_secs(),
        status,
        user: auth_user_info(state, &user).await?,
    })
}

/// Stores a stronger hash of the password that just signed in. Best effort: a failure keeps the
/// old hash, which still verifies, and is logged.
pub(crate) async fn rehash_after_sign_in<S: SharedRuntimeState>(
    state: &S,
    verified: &aster_forge_auth::credentials::VerifiedCredential<
        aster_forge_auth::accounts::LoginAccount,
        LoginIdentifier,
    >,
    password: &str,
) {
    let kernel = state.accounts();
    let result = match kernel.hasher().hash_password(password).await {
        Ok(hash) => kernel
            .accounts()
            .rehash(verified.account(), &hash)
            .await
            .map_err(AsterError::from),
        Err(error) => Err(AsterError::internal_error(format!(
            "password rehash: {error}"
        ))),
    };
    if let Err(error) = result {
        tracing::warn!(error = %error, "password rehash after sign-in failed");
    }
}

/// The verifier's error: the lookup's database error or the hash workers'.
fn credential_error(
    error: CredentialError<aster_forge_auth::accounts::AccountStoreError>,
) -> AsterError {
    match error {
        CredentialError::Lookup(error) => AsterError::from(error),
        other => AsterError::internal_error(format!("password verification: {other}")),
    }
}
