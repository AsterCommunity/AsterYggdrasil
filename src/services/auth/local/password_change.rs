//! Changing one's own password, through Forge's account flows: in a signed-in session (or one
//! restricted to the change an administrator required), with the current password. This session
//! goes on with a new token pair; every other session and every reset link of the account ends,
//! and Forge writes the audit entry in the same transaction.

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
/// password policy checks it) and answers this session's new browser session.
pub async fn change_password<S>(
    state: &S,
    checked: SourceChecked,
    proof: &PasswordChangeProof,
    current: &str,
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
        PasswordChange::Changed(issued) => PanelSession::issue(state, checked, issued, lifetimes),
        PasswordChange::WrongPassword => Err(AsterError::auth_invalid_credentials(
            "current password is incorrect",
        )),
        PasswordChange::Backoff { retry_after } => Err(AsterError::rate_limited(format!(
            "too many attempts; retry in {} seconds",
            retry_after.as_secs().max(1)
        ))),
        PasswordChange::SamePassword => Err(AsterError::validation_error_code(
            AsterErrorCode::AuthPasswordPolicyFailed,
            "the new password must differ from the current one",
        )),
        PasswordChange::PasswordRejected(rejected) => Err(super::password_rejected(&rejected)),
        // Forge answers a sign-in older than its recent window, as a session that ended, with
        // `SignInAgain`: the client confirms it's the user (`/auth/reverify`) and repeats; a
        // confirmation of an ended session answers `auth.sign_in_again`.
        // FIXME(AsterForge#861): the verified current password proves the sign-in recent; drop
        // this answer once Forge counts it.
        PasswordChange::SignInAgain => Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthRecentSignInRequired,
            "confirm it's you to change your password",
        )),
    }
}
