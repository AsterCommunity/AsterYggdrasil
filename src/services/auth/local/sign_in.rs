//! Panel sign-in on Forge's account kernel: a first factor (a password through the
//! `CredentialVerifier`, or a passkey) completes through the sign-in step without second factors
//! and issues a session in Forge's session table, with Yggdrasil's extras (address, user agent)
//! written in the same transaction. Refresh rotates on the session row; signing out revokes it.
//! The browser's cookies are Forge's (`BrowserSessions`): the routes copy them onto the response.
//!
//! The answers are Forge's: an unknown name, a wrong password, a disabled account and one awaiting
//! activation all get the one "invalid credentials" answer; only a backoff is distinguishable,
//! and a sign-in while the account's access review is due, which names the way out.
//!
//! A password that verified hands its account out only through Forge's admission
//! (`CredentialVerifier::admit`), which refuses before any hash and replaces an outdated hash of
//! an admitted login (AsterForge#806).

use actix_web::{HttpMessage, HttpRequest};
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::lifecycle::Reason;
use aster_forge_auth::accounts::{AccountStoreError, LoginAccount};
use aster_forge_auth::browser::{BrowserRefresh, SignOut, SourceChecked};
use aster_forge_auth::cookies::{Answered, CookieIntent};
use aster_forge_auth::credentials::{
    Admission, Admitted, CredentialAttempt, CredentialError, CredentialOutcome, VerifiedCredential,
};
use aster_forge_auth::sessions::IssuedSession;
use aster_forge_auth::sign_in::{FirstFactor, SecondFactorInput, SignInLock};
use aster_forge_db::clock::WaitBound;
use aster_forge_db::transaction::with_transaction;
use aster_forge_utils::net::ClientAddress;
use aster_forge_validation::identity::login::LoginIdentifier;

use super::session::PanelSession;
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::auth_session_extra_repo::{self, SessionClient};
use crate::db::repository::passkey_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::runtime::accounts::token_lifetimes;
use crate::services::auth::request::refusal_error;
use crate::services::ops::audit;
use aster_forge_middleware::browser::BrowserHeaders;

/// What a password sign-in ended with.
#[derive(Debug)]
pub enum PasswordSignIn {
    /// Signed in: a new session.
    SignedIn(PanelSession),
    /// The name and client address are backing off; nothing was checked. Answer 429.
    Backoff {
        /// Whole seconds until the next attempt is admitted, for `Retry-After`.
        retry_after_seconds: u64,
    },
}

/// The client a request comes from, for the session's extras and the backoff's bucket.
pub(crate) struct RequestClient {
    address: ClientAddress,
    user_agent: Option<String>,
}

impl RequestClient {
    /// The client of `req`: the `ClientAddress` Forge's middleware resolved from the trusted
    /// proxies (never the raw peer, which behind a proxy is the proxy), and its user agent.
    ///
    /// # Errors
    ///
    /// An internal error without a client address: the middleware is missing (a wiring bug), and
    /// without the address there is no backoff bucket to count the attempt in.
    pub(crate) fn of(req: &HttpRequest) -> Result<Self> {
        let address = req
            .extensions()
            .get::<ClientAddress>()
            .copied()
            .ok_or_else(|| {
                AsterError::internal_error(
                    "the request has no client address: ClientAddressMiddleware is missing",
                )
            })?;
        Ok(Self {
            address,
            user_agent: super::user_agent(req),
        })
    }

    /// The client address: the login backoff's source and what the session's extras store.
    pub(crate) const fn address(&self) -> ClientAddress {
        self.address
    }

    /// The client address as the session's extras store it.
    pub(crate) fn ip_text(&self) -> String {
        self.address.ip().to_string()
    }

    /// The user agent, as the session's extras store it.
    pub(crate) fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }
}

/// The answer to a first factor refused while the account's access review is due: only the
/// session the password reset signed in may go on.
fn access_review_pending() -> AsterError {
    AsterError::conflict_code(
        AsterErrorCode::AuthAccessReviewPending,
        "finish the account review in the session you reset the password in, or reset it again",
    )
}

/// What Forge's admission answered for a password that verified.
#[expect(
    clippy::large_enum_variant,
    reason = "`Admitted` holds the login account and its identifier (the enum is at least 208 \
              bytes); it is Forge's only way to a password first factor, so it is moved on whole. \
              The refusals carry nothing, and there is one value per sign-in"
)]
pub(crate) enum PasswordAdmission {
    /// The login may go on; an outdated hash was replaced.
    Admitted(Admitted<LoginAccount, LoginIdentifier>),
    /// The account's access review is due.
    AccessReviewInProgress,
    /// Any other refusal: answered as a wrong password.
    Refused,
}

/// Admits a password that verified (AsterForge#806): the store's sign-in rule decides first and
/// nothing is hashed on a refusal; an admitted login with an outdated hash gets it replaced.
///
/// # Errors
///
/// The store's error.
pub(crate) async fn admit_password<S: SharedRuntimeState>(
    state: &S,
    accepted: VerifiedCredential<LoginAccount, LoginIdentifier>,
) -> Result<PasswordAdmission> {
    let kernel = state.accounts();
    let admission = kernel
        .credentials()
        .admit(accepted, kernel.accounts())
        .await
        .map_err(credential_error)?;
    Ok(match admission {
        Admission::Admitted(admitted) => PasswordAdmission::Admitted(admitted),
        Admission::Refused(Reason::AccessReviewInProgress) => {
            tracing::debug!(
                reason = "access_review_in_progress",
                "password sign-in refused by the admission"
            );
            PasswordAdmission::AccessReviewInProgress
        }
        Admission::Refused(reason) => {
            tracing::debug!(reason = ?reason, "password sign-in refused by the admission");
            PasswordAdmission::Refused
        }
    })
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
    pub(super) async fn holds<C: sea_orm::ConnectionTrait>(self, txn: &C) -> Result<bool> {
        match self {
            Self::Nothing => Ok(true),
            Self::Passkey { passkey_id } => {
                Ok(passkey_repo::find_by_id(txn, passkey_id).await?.is_some())
            }
        }
    }
}

/// What a password check gave: the account's first factor, or a backoff.
pub(crate) enum PasswordFactor {
    /// The password verified and Forge's admission let the login go on (an outdated hash was
    /// replaced).
    Passed(FirstFactor),
    /// The name and client address are backing off; nothing was checked.
    Backoff {
        /// Whole seconds until the next attempt is admitted, for `Retry-After`.
        retry_after_seconds: u64,
    },
}

/// Checks `password` for `identifier` with Forge's verifier (its backoff and attempt bucket)
/// and admission: the password sign-in's first factor, and the confirmation in place's.
///
/// # Errors
///
/// [`AsterError::auth_invalid_credentials`] for every refusal,
/// [`AsterErrorCode::AuthAccessReviewPending`] while the account's access review is due, and the
/// database or hash worker's error.
pub(crate) async fn password_factor<S: SharedRuntimeState>(
    state: &S,
    identifier: &str,
    password: &str,
    client: &RequestClient,
) -> Result<PasswordFactor> {
    let kernel = state.accounts();
    let outcome = kernel
        .credentials()
        .verify(
            CredentialAttempt {
                identifier,
                password,
                source: client.address(),
            },
            |identifier: &LoginIdentifier| {
                let identifier = identifier.clone();
                let (accounts, db) = (kernel.accounts().clone(), state.writer_db().clone());
                async move { accounts.find_login_in(&db, &identifier).await }
            },
        )
        .await
        .map_err(credential_error)?;
    let accepted = match outcome {
        CredentialOutcome::Accepted(accepted) => accepted,
        CredentialOutcome::Rejected(rejection) => {
            tracing::debug!(reason = rejection.reason().as_str(), "password refused");
            return Err(AsterError::auth_invalid_credentials("invalid credentials"));
        }
        CredentialOutcome::Backoff {
            retry_after_seconds,
        } => {
            tracing::debug!(retry_after_seconds, "password check backed off");
            return Ok(PasswordFactor::Backoff {
                retry_after_seconds,
            });
        }
    };
    match admit_password(state, accepted).await? {
        PasswordAdmission::Admitted(admitted) => {
            Ok(PasswordFactor::Passed(FirstFactor::password(&admitted)))
        }
        PasswordAdmission::AccessReviewInProgress => Err(access_review_pending()),
        PasswordAdmission::Refused => {
            Err(AsterError::auth_invalid_credentials("invalid credentials"))
        }
    }
}

/// Signs in with a username (or address) and password, and issues a panel session on the request
/// whose source was `checked`. Records the `login` auth event from the outcome.
///
/// # Errors
///
/// [`AsterError::auth_invalid_credentials`] for every refusal, and the database or hash
/// worker's error.
pub async fn sign_in_with_password<S: SharedRuntimeState>(
    state: &S,
    identifier: &str,
    password: &str,
    checked: SourceChecked,
    req: &HttpRequest,
) -> Result<PasswordSignIn> {
    let result = sign_in_with_password_inner(state, identifier, password, checked, req).await;
    let (status, reason) = match &result {
        Ok(PasswordSignIn::SignedIn(_)) => ("success", "ok"),
        Ok(PasswordSignIn::Backoff { .. }) => ("failure", "backoff"),
        Err(error) => ("failure", login_failure_reason(error)),
    };
    state.metrics().record_auth_event("login", status, reason);
    result
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "unclassified login errors share the generic error label"
)]
fn login_failure_reason(error: &AsterError) -> &'static str {
    match error.api_error_code() {
        AsterErrorCode::AuthCredentialsFailed => "invalid_credentials",
        AsterErrorCode::AuthAccessReviewPending => "access_review_pending",
        AsterErrorCode::RateLimited => "rate_limited",
        _ => "error",
    }
}

/// Inner body without the auth-event recording.
async fn sign_in_with_password_inner<S: SharedRuntimeState>(
    state: &S,
    identifier: &str,
    password: &str,
    checked: SourceChecked,
    req: &HttpRequest,
) -> Result<PasswordSignIn> {
    let client = RequestClient::of(req)?;
    let factor = match password_factor(state, identifier, password, &client).await? {
        PasswordFactor::Passed(factor) => factor,
        PasswordFactor::Backoff {
            retry_after_seconds,
        } => {
            tracing::debug!(
                retry_after_seconds,
                reason = "backoff",
                "auth password sign-in rejected"
            );
            return Ok(PasswordSignIn::Backoff {
                retry_after_seconds,
            });
        }
    };
    let Some(session) =
        issue_panel_session(state, checked, &factor, FactorRecheck::Nothing, &client).await?
    else {
        tracing::debug!(
            reason = "sign_in_unavailable",
            "auth password sign-in rejected"
        );
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    };
    tracing::debug!(
        user_id = session.account().get(),
        "auth password sign-in completed"
    );
    let audit_ctx = audit::AuditContext::from_request(req, session.account().get());
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserLogin,
        audit::AuditEntityType::AuthSession,
        None,
        Some(session.username()),
        audit::details(audit::LoginAuditDetails { identifier }),
    )
    .await;
    Ok(PasswordSignIn::SignedIn(session))
}

/// Completes a first factor without a second one and issues a panel session in one transaction,
/// with the session's extras: `None` when the account may not sign in (gone, disabled, awaiting
/// activation, its sessions ended after the factor passed). The password and passkey sign-ins
/// both end here; `recheck` names what the factor relied on that must still be there under the
/// account's lock. `checked` is the request's source check, which issuing the cookies takes.
///
/// # Errors
///
/// [`AsterErrorCode::AuthAccessReviewPending`] while the account's access review is due and the
/// factor is not the reset's; the store's or the repository's database error.
pub(crate) async fn issue_panel_session<S: SharedRuntimeState>(
    state: &S,
    checked: SourceChecked,
    factor: &FirstFactor,
    recheck: FactorRecheck,
    client: &RequestClient,
) -> Result<Option<PanelSession>> {
    let kernel = state.accounts();
    let lifetimes = token_lifetimes(state.runtime_config())?;
    let address = client.ip_text();
    let issued = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Option<IssuedSession>> {
            let pending = match kernel.accounts().lock_first_factor(auth, factor).await? {
                SignInLock::Pending(pending) => pending,
                SignInLock::AccessReviewInProgress => return Err(access_review_pending()),
                SignInLock::Refused => return Ok(None),
            };
            if !recheck.holds(&pending.auth().transaction()).await? {
                return Ok(None);
            }
            let Some(signed_in) = kernel
                .no_second_factors()
                .sign_in(pending, SecondFactorInput::None)
                .await?
            else {
                return Ok(None);
            };
            let (held, issued) = kernel.sessions().issue_in(signed_in, lifetimes).await?;
            auth_session_extra_repo::create(
                &held.auth().transaction(),
                issued.session().as_str(),
                &SessionClient {
                    user_agent: client.user_agent(),
                    ip_address: Some(&address),
                },
                held.locked_at(),
            )
            .await?;
            Ok(Some(issued))
        },
    )
    .await?;
    let Some(issued) = issued else {
        tracing::debug!(
            reason = "sign_in_unavailable",
            "auth panel session not issued"
        );
        return Ok(None);
    };
    let session = PanelSession::issue(state, checked, issued, lifetimes)?;
    tracing::debug!(
        user_id = session.account().get(),
        "auth panel session issued"
    );
    Ok(Some(session))
}

/// What a browser refresh did.
#[derive(Debug)]
pub enum PanelRefresh {
    /// The session's new pair, in the answer's cookies.
    Rotated(PanelSession),
    /// Refused (the refresh token is gone, stale or expired): the session's cookies are cleared
    /// with these, and the client signs in again.
    Refused(Vec<CookieIntent>),
}

/// Rotates the session of the request's refresh cookie into a new pair (Forge reads only the
/// cookie, after the source and CSRF checks), records the refresh on the session's extras and
/// the `refresh` auth event from the outcome.
///
/// # Errors
///
/// The CSRF and forbidden answers of a forged request (nothing changed), and the database error.
pub async fn refresh<S: SharedRuntimeState>(state: &S, req: &HttpRequest) -> Result<PanelRefresh> {
    let result = refresh_inner(state, req).await;
    let (status, reason) = match &result {
        Ok(PanelRefresh::Rotated(_)) => ("success", "ok"),
        Ok(PanelRefresh::Refused(_)) => ("failure", "refused"),
        Err(error) => ("failure", refresh_failure_reason(error)),
    };
    state.metrics().record_auth_event("refresh", status, reason);
    result
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "unclassified refresh errors share the generic error label"
)]
fn refresh_failure_reason(error: &AsterError) -> &'static str {
    match error.api_error_code() {
        AsterErrorCode::AuthCsrfMissing
        | AsterErrorCode::AuthCsrfInvalid
        | AsterErrorCode::AuthRequestSourceUntrusted => "forbidden",
        AsterErrorCode::AuthTokenInvalid | AsterErrorCode::AuthTokenExpired => "invalid",
        AsterErrorCode::RateLimited => "rate_limited",
        _ => "error",
    }
}

/// Inner body without the auth-event recording.
async fn refresh_inner<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
) -> Result<PanelRefresh> {
    let lifetimes = token_lifetimes(state.runtime_config())?;
    let headers = BrowserHeaders::from_actix(req)?;
    let browser = state.accounts().browser(state.runtime_config());
    let answered = browser.refresh(&headers.request(), lifetimes).await?;
    let session = match answered.answer {
        BrowserRefresh::Rotated(session) => session,
        BrowserRefresh::Refused(refusal) => {
            tracing::debug!(refusal = ?refusal, "refresh refused");
            return Ok(PanelRefresh::Refused(answered.cookies));
        }
        BrowserRefresh::Rejected(refusal) => return Err(refusal_error(refusal)),
    };
    let client = RequestClient::of(req)?;
    let address = client.ip_text();
    auth_session_extra_repo::touch(
        state.writer_db(),
        session.session().as_str(),
        &SessionClient {
            user_agent: client.user_agent(),
            ip_address: Some(&address),
        },
        // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
        state.clock().now_unlocked(WaitBound::NoLock)?,
    )
    .await?;
    let session = PanelSession::of(
        Answered {
            answer: session,
            cookies: answered.cookies,
        },
        lifetimes,
    );
    tracing::debug!(user_id = session.account().get(), "auth refresh completed");
    let audit_ctx = audit::AuditContext::from_request(req, session.account().get());
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserRefreshToken,
        audit::AuditEntityType::AuthSession,
        None,
        Some(session.username()),
        None,
    )
    .await;
    Ok(PanelRefresh::Rotated(session))
}

/// What a browser sign-out did: whether a live session was revoked, and the cookies that clear
/// the browser's session.
#[derive(Debug)]
pub struct PanelSignOut {
    /// Whether the cookies named a live session, now revoked.
    pub revoked: bool,
    /// The cookies to clear.
    pub cookies: Vec<CookieIntent>,
}

/// Signs the browser out (Forge, AsterForge#732): revokes the session its access cookie names,
/// or the one its refresh cookie names once the access token expired, whatever the session's
/// restriction, and clears the cookies.
///
/// # Errors
///
/// The CSRF and forbidden answers of a forged request (nothing revoked, no cookie touched), and
/// the database error (the cookies stay; the client retries).
pub async fn sign_out<S: SharedRuntimeState>(state: &S, req: &HttpRequest) -> Result<PanelSignOut> {
    let headers = BrowserHeaders::from_actix(req)?;
    let browser = state.accounts().browser(state.runtime_config());
    let answered = browser.sign_out(&headers.request()).await?;
    let revoked = match answered.answer {
        SignOut::Revoked { account, username } => {
            let audit_ctx = audit::AuditContext::from_request(req, account.get());
            audit::log(
                state,
                &audit_ctx,
                audit::AuditAction::UserLogout,
                audit::AuditEntityType::AuthSession,
                None,
                Some(username.as_str()),
                None,
            )
            .await;
            tracing::debug!(user_id = account.get(), "auth sign-out completed");
            true
        }
        SignOut::NothingLive => {
            tracing::debug!(outcome = "no_live_session", "auth sign-out completed");
            false
        }
        SignOut::Rejected(refusal) => {
            tracing::debug!("auth sign-out rejected");
            return Err(refusal_error(refusal));
        }
    };
    Ok(PanelSignOut {
        revoked,
        cookies: answered.cookies,
    })
}

/// The verifier's error: the lookup's database error or the hash workers'.
pub(crate) fn credential_error(error: CredentialError<AccountStoreError>) -> AsterError {
    match error {
        CredentialError::Lookup(error) => AsterError::from(error),
        other => AsterError::internal_error(format!("password verification: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{login_failure_reason, refresh_failure_reason};
    use crate::api::error_code::AsterErrorCode;
    use crate::errors::AsterError;

    #[test]
    fn login_and_refresh_failure_reasons_map_every_auth_code() {
        for (error, expected) in [
            (
                AsterError::auth_invalid_credentials("wrong"),
                "invalid_credentials",
            ),
            (
                AsterError::auth_forbidden_code(AsterErrorCode::AuthAccessReviewPending, "review"),
                "access_review_pending",
            ),
            (AsterError::rate_limited("slow down"), "rate_limited"),
            (AsterError::internal_error("boom"), "error"),
        ] {
            assert_eq!(login_failure_reason(&error), expected);
        }
        for (error, expected) in [
            (
                AsterError::validation_error_code(AsterErrorCode::AuthCsrfMissing, "csrf"),
                "forbidden",
            ),
            (
                AsterError::validation_error_code(AsterErrorCode::AuthCsrfInvalid, "csrf"),
                "forbidden",
            ),
            (
                AsterError::auth_forbidden_code(
                    AsterErrorCode::AuthRequestSourceUntrusted,
                    "source",
                ),
                "forbidden",
            ),
            (AsterError::auth_token_invalid("token"), "invalid"),
            (AsterError::rate_limited("slow down"), "rate_limited"),
            (AsterError::internal_error("boom"), "error"),
        ] {
            assert_eq!(refresh_failure_reason(&error), expected);
        }
    }
}
