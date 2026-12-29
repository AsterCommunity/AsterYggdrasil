//! "Confirm it's you" in a live session, on Forge's `AccountStore::reverify`: an operation that
//! needs a recent sign-in (adding a passkey, linking an external account, asking for a new address)
//! answers `403 auth.recent_sign_in_required`; the user confirms with a password or a
//! passkey, and the same session counts as just signed in. Nothing else changes: no session ends,
//! no token or cookie is issued, and the client repeats the operation.
//!
//! The account has no second factor (`NoSecondFactors`), so a password or a passkey confirms on
//! its own. A session that ended meanwhile answers `401 auth.sign_in_again`.

use actix_web::HttpRequest;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::sign_in::{FirstFactor, ReverifyInput, ReverifyLock};
use aster_forge_db::transaction::with_transaction;
use serde::Serialize;

use super::sign_in::{FactorRecheck, PasswordFactor, RequestClient, password_factor};
use super::signed_in::SignedInUser;
use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit;

/// What a confirmation with a password ended with.
#[derive(Debug)]
pub enum PasswordReverification {
    /// The session counts as just signed in: repeat the operation.
    Confirmed,
    /// The name and client address are backing off; nothing was checked. Answer 429.
    Backoff {
        /// Whole seconds until the next attempt is admitted, for `Retry-After`.
        retry_after_seconds: u64,
    },
}

/// How the user confirmed, for the audit entry.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReverifyMethod {
    /// The account's password.
    Password,
    /// One of the account's passkeys.
    Passkey {
        /// The passkey row.
        passkey_id: i64,
    },
}

#[derive(Serialize)]
struct ReverifyAuditDetails {
    method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    passkey_id: Option<i64>,
}

/// What the confirmation's transaction decided.
enum Confirmation {
    Confirmed,
    /// The session ended, or the account may no longer sign in.
    SignInAgain,
    /// The factor is not this account's at its current version, or what it relied on is gone.
    Refused,
}

/// Confirms `user`'s session with the account's password: checked by Forge's verifier with its
/// backoff and attempt bucket, then confirmed in place.
///
/// # Errors
///
/// `401 auth.credentials_failed` for a wrong password, `401 auth.sign_in_again` when the session
/// ended meanwhile, and the database or hash worker's error.
pub async fn reverify_with_password<S: SharedRuntimeState>(
    state: &S,
    user: &SignedInUser,
    password: &str,
    req: &HttpRequest,
) -> Result<PasswordReverification> {
    let client = RequestClient::of(req)?;
    let factor = match password_factor(state, user.user().username(), password, &client).await? {
        PasswordFactor::Passed(factor) => factor,
        PasswordFactor::Backoff {
            retry_after_seconds,
        } => {
            tracing::debug!(
                retry_after_seconds,
                reason = "backoff",
                "auth reverify rejected"
            );
            return Ok(PasswordReverification::Backoff {
                retry_after_seconds,
            });
        }
    };
    confirm_in_place(
        state,
        user,
        &factor,
        FactorRecheck::Nothing,
        ReverifyMethod::Password,
        req,
    )
    .await?;
    tracing::debug!(
        user_id = user.user().id(),
        "auth password reverify completed"
    );
    Ok(PasswordReverification::Confirmed)
}

/// Confirms `user`'s session with `factor` in one transaction under the account's lock: Forge
/// checks the session is live, takes the factor (it must be this account's at its current
/// version) and writes the session's new sign-in time. Audited as `user_reverify`.
///
/// # Errors
///
/// `401 auth.sign_in_again` when the session ended, `401 auth.credentials_failed` when the
/// factor is refused, and the database error.
pub(crate) async fn confirm_in_place<S: SharedRuntimeState>(
    state: &S,
    user: &SignedInUser,
    factor: &FirstFactor,
    recheck: FactorRecheck,
    method: ReverifyMethod,
    req: &HttpRequest,
) -> Result<()> {
    let proof = user.proof()?;
    let kernel = state.accounts();
    let confirmation = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Confirmation> {
            let ReverifyLock::Pending(pending) = kernel.accounts().reverify(auth, &proof).await?
            else {
                return Ok(Confirmation::SignInAgain);
            };
            if !recheck.holds(&pending.auth().transaction()).await? {
                return Ok(Confirmation::Refused);
            }
            let Some(reverified) = kernel
                .no_second_factors()
                .sign_in(pending, ReverifyInput::FirstFactor(factor))
                .await?
            else {
                return Ok(Confirmation::Refused);
            };
            tracing::debug!(
                signed_in_at = %reverified.signed_in_at(),
                "session confirmed in place"
            );
            Ok(Confirmation::Confirmed)
        },
    )
    .await?;
    match confirmation {
        Confirmation::Confirmed => {}
        Confirmation::SignInAgain => return Err(sign_in_again()),
        Confirmation::Refused => {
            return Err(AsterError::auth_invalid_credentials("invalid credentials"));
        }
    }
    let (method_name, passkey_id) = match method {
        ReverifyMethod::Password => ("password", None),
        ReverifyMethod::Passkey { passkey_id } => ("passkey", Some(passkey_id)),
    };
    audit::log(
        state,
        &audit::AuditContext::from_request(req, user.user().id()),
        audit::AuditAction::UserReverify,
        audit::AuditEntityType::AuthSession,
        None,
        Some(user.user().username()),
        audit::details(ReverifyAuditDetails {
            method: method_name,
            passkey_id,
        }),
    )
    .await;
    Ok(())
}

fn sign_in_again() -> AsterError {
    AsterError::auth_unauthorized_code(
        AsterErrorCode::AuthSignInAgain,
        "the session has ended; sign in again",
    )
}
