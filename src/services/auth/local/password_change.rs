//! Changing one's own password, through Forge's account flows: in a signed-in session (or one
//! restricted to the change an administrator required), with the current password. This session
//! goes on with a new token pair; every other session and every reset link of the account ends,
//! and Forge writes the audit entry in the same transaction.

use std::net::IpAddr;

use aster_forge_auth::flows::{PasswordChange, PasswordChangeRequest};
use aster_forge_auth::sessions::PasswordChangeProof;

use super::session::AuthTokenBundle;
use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// Changes the password of the session's account from `current` to `new`, after Yggdrasil's
/// password rules, and answers this session's new token pair.
pub async fn change_password<S>(
    state: &S,
    proof: &PasswordChangeProof,
    current: &str,
    new: &str,
    source: IpAddr,
    req: &HttpRequest,
) -> Result<AuthTokenBundle>
where
    S: SharedRuntimeState,
{
    super::validate_password(new)?;
    let info = AuditRequestInfo::from_request(req);
    let request = PasswordChangeRequest {
        proof,
        current,
        new,
        source,
    };
    match state
        .account_flows()
        .change_password(
            state.sessions(),
            request,
            super::token_lifetimes(state)?,
            &info,
        )
        .await?
    {
        PasswordChange::Changed(issued) => super::issued_bundle(state, issued).await,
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
        // `validate_password` bounds the length below the verifier's limit.
        PasswordChange::PasswordTooLong => Err(AsterError::validation_error_code(
            AsterErrorCode::AuthPasswordPolicyFailed,
            "password must be 8-128 characters",
        )),
        PasswordChange::SignInAgain => Err(AsterError::auth_unauthorized_code(
            AsterErrorCode::AuthSignInAgain,
            "sign in again to change your password",
        )),
    }
}
