//! The password reset by a mailed link, through Forge's account flows: the request (answered
//! alike for every address), the preview before the form, and the confirmation, which signs the
//! account in to review its access.

use aster_forge_auth::flows::{PasswordReset, ResetPreview};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::activation::request_refused;
use super::session::{AuthTokenBundle, AuthTokenResponse};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// What a reset link would do, for the reset page before its form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum PasswordResetPreview {
    /// The link works; passkeys and linked sign-ins stay.
    KeepsCredentials,
    /// The link works; the address was never proven, so the reset also removes the account's
    /// passkeys, linked sign-ins and launcher sessions. The page says so first.
    RemovesCredentials,
    /// The link is unknown, used, expired or superseded, or the account no longer takes it.
    LinkNotValid,
}

/// Client-safe answer to a reset's confirmation; tokens travel in cookies.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PasswordResetResponse {
    /// The session the reset opened, restricted to reviewing the account's access; absent when
    /// the password is set but the account may not sign in right now.
    pub session: Option<AuthTokenResponse>,
}

/// The answer to a reset's confirmation.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one outcome per request, moved straight into the response"
)]
pub enum PasswordResetOutcome {
    /// The password is set and the account signed in, restricted to reviewing its access.
    SignedIn(AuthTokenBundle),
    /// The password is set, but the account may not sign in right now.
    SignInLater,
    /// The link is unknown, used, expired or superseded, or the account no longer takes it.
    LinkNotValid,
}

/// Queues a password reset for `email`. The answer is the same for every address; Forge's worker
/// mails a link to the account with that address, if it may have one, within the request
/// allowance.
///
/// # Errors
///
/// A malformed address is a validation error; a stopped mail worker is retryable.
pub fn request_password_reset<S>(state: &S, email: &str, info: AuditRequestInfo) -> Result<()>
where
    S: SharedRuntimeState,
{
    state
        .accounts()
        .flows()
        .request_password_reset(email.trim(), info)
        .map_err(request_refused)
}

/// What the reset link `token` would do, read without a lock.
pub async fn preview_password_reset<S>(state: &S, token: &str) -> Result<PasswordResetPreview>
where
    S: SharedRuntimeState,
{
    Ok(
        match state
            .accounts()
            .flows()
            .preview_password_reset(token.trim())
            .await?
        {
            ResetPreview::KeepsCredentials => PasswordResetPreview::KeepsCredentials,
            ResetPreview::RemovesCredentials => PasswordResetPreview::RemovesCredentials,
            ResetPreview::LinkNotValid => PasswordResetPreview::LinkNotValid,
        },
    )
}

/// Sets the new password with the reset link `token`, after Yggdrasil's password rules, then
/// signs the account in. Every session, other link and pending email change of the account ends;
/// an unproven account also loses its passkeys, linked sign-ins and launcher sessions.
pub async fn confirm_password_reset<S>(
    state: &S,
    token: &str,
    new_password: &str,
    req: &HttpRequest,
) -> Result<PasswordResetOutcome>
where
    S: SharedRuntimeState,
{
    super::validate_password(new_password)?;
    let info = AuditRequestInfo::from_request(state, req);
    match state
        .accounts()
        .flows()
        .confirm_password_reset(token.trim(), new_password, &info)
        .await?
    {
        PasswordReset::Reset(done) => Ok(
            match super::activation::sign_in_after(state, &done.first_factor(), req).await? {
                Some(bundle) => PasswordResetOutcome::SignedIn(bundle),
                // The password is set; the account may not sign in now (disabled meanwhile).
                None => PasswordResetOutcome::SignInLater,
            },
        ),
        PasswordReset::LinkNotValid => Ok(PasswordResetOutcome::LinkNotValid),
        // `validate_password` bounds the length below the verifier's limit.
        PasswordReset::PasswordTooLong => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::AuthPasswordPolicyFailed,
            "password must be 8-128 characters",
        )),
    }
}
