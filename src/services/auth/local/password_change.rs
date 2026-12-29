//! Changing one's own password, through Forge's account flows: in a signed-in session (or one
//! restricted to the change an administrator required), with the current password; an account
//! without one (created by an external provider) sets its first password without it, proven by
//! the recent sign-in. This session goes on with a new token pair; every other session and every
//! reset link of the account ends, and Forge writes the audit entry in the same transaction.

use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::flows::{PasswordChange, PasswordChangeRequest};
use aster_forge_auth::sessions::PasswordChangeProof;
use aster_forge_utils::net::ClientAddress;

use super::session::PanelSession;
use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::runtime::accounts::token_lifetimes;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// Changes the password of the session's account from `current` to `new` (the verifier's
/// password policy checks it) and answers this session's new browser session. `current` is
/// `None` only for an account without a password, setting its first one.
pub async fn change_password<S>(
    state: &S,
    checked: SourceChecked,
    proof: &PasswordChangeProof,
    current: Option<&str>,
    new: &str,
    source: ClientAddress,
    req: &HttpRequest,
) -> Result<PanelSession>
where
    S: SharedRuntimeState,
{
    let info = AuditRequestInfo::from_request(req);
    let lifetimes = token_lifetimes(state.runtime_config())?;
    let request = PasswordChangeRequest {
        proof,
        current,
        new,
        source,
    };
    match state
        .accounts()
        .flows()
        .change_password(state.accounts().sessions(), request, lifetimes, &info)
        .await?
    {
        PasswordChange::Changed(issued) => {
            let session = PanelSession::issue(state, checked, issued, lifetimes)?;
            tracing::debug!(
                user_id = session.account().get(),
                "auth password change completed"
            );
            Ok(session)
        }
        PasswordChange::WrongPassword => {
            tracing::debug!(reason = "wrong_password", "auth password change rejected");
            Err(AsterError::auth_invalid_credentials(
                "current password is incorrect",
            ))
        }
        PasswordChange::Backoff { retry_after } => {
            tracing::debug!(reason = "backoff", "auth password change rejected");
            Err(AsterError::rate_limited(format!(
                "too many attempts; retry in {} seconds",
                retry_after.as_secs().max(1)
            )))
        }
        PasswordChange::SamePassword => {
            tracing::debug!(reason = "same_password", "auth password change rejected");
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthPasswordPolicyFailed,
                "the new password must differ from the current one",
            ))
        }
        PasswordChange::PasswordRejected(rejected) => {
            tracing::debug!(
                reason = "password_rejected",
                "auth password change rejected"
            );
            Err(super::password_rejected(&rejected))
        }
        // With a current password the change needs no recent sign-in (AsterForge#861): the
        // current password proves who asks. `SignInAgain` is a session that ended or changed
        // meanwhile, or (a first password) one that signed in too long ago.
        PasswordChange::SignInAgain => {
            tracing::debug!(reason = "sign_in_again", "auth password change rejected");
            Err(AsterError::auth_unauthorized_code(
                AsterErrorCode::AuthSignInAgain,
                "sign in again to change your password",
            ))
        }
        PasswordChange::CurrentPasswordRequired => {
            tracing::debug!(
                reason = "current_password_required",
                "auth password change rejected"
            );
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthCurrentPasswordRequired,
                "current password is required",
            ))
        }
    }
}
