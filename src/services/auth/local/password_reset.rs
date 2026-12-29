//! The password reset by a mailed link, through Forge's account flows: the request (answered
//! alike for every address), the preview before the form, and the confirmation, which signs the
//! account in to review its access.

use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::flows::{PasswordReset, ResetPreview};
use aster_forge_utils::url::RequestOrigin;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::activation::request_refused;
use super::session::{AuthTokenResponse, PanelSession};
use crate::errors::Result;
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
pub enum PasswordResetOutcome {
    /// The password is set and the account signed in, restricted to reviewing its access.
    SignedIn(PanelSession),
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
pub fn request_password_reset<S>(
    state: &S,
    email: &str,
    origin: &RequestOrigin,
    info: AuditRequestInfo,
) -> Result<()>
where
    S: SharedRuntimeState,
{
    let result = state
        .accounts()
        .flows()
        .request_password_reset(email.trim(), origin, info)
        .map_err(request_refused);
    if result.is_ok() {
        tracing::debug!("auth password reset request accepted");
    }
    result
}

/// What the reset link `token` would do, read without a lock.
pub async fn preview_password_reset<S>(state: &S, token: &str) -> Result<PasswordResetPreview>
where
    S: SharedRuntimeState,
{
    let preview = match state
        .accounts()
        .flows()
        .preview_password_reset(token.trim())
        .await?
    {
        ResetPreview::KeepsCredentials => PasswordResetPreview::KeepsCredentials,
        ResetPreview::RemovesCredentials => PasswordResetPreview::RemovesCredentials,
        ResetPreview::LinkNotValid => PasswordResetPreview::LinkNotValid,
    };
    let outcome = match preview {
        PasswordResetPreview::KeepsCredentials => "keeps_credentials",
        PasswordResetPreview::RemovesCredentials => "removes_credentials",
        PasswordResetPreview::LinkNotValid => "link_not_valid",
    };
    tracing::debug!(outcome, "auth password reset preview completed");
    Ok(preview)
}

/// Sets the new password with the reset link `token` (the verifier's password policy checks it),
/// then signs the account in on a request whose source was `checked`. Every session, other link
/// and pending email change of the account ends; an unproven account also loses its passkeys,
/// linked sign-ins and launcher sessions.
pub async fn confirm_password_reset<S>(
    state: &S,
    checked: SourceChecked,
    token: &str,
    new_password: &str,
    req: &HttpRequest,
) -> Result<PasswordResetOutcome>
where
    S: SharedRuntimeState,
{
    let info = AuditRequestInfo::from_request(req);
    let client = super::sign_in::RequestClient::of(req)?;
    match state
        .accounts()
        .flows()
        .confirm_password_reset(token.trim(), new_password, &info)
        .await?
    {
        PasswordReset::Reset(done) => {
            // Forge's lock checks the account version the link was confirmed at.
            let session = super::sign_in::issue_panel_session(
                state,
                checked,
                &done.first_factor(),
                super::sign_in::FactorRecheck::Nothing,
                &client,
            )
            .await?;
            Ok(match session {
                Some(session) => {
                    tracing::debug!(
                        user_id = session.account().get(),
                        outcome = "signed_in",
                        "auth password reset completed"
                    );
                    PasswordResetOutcome::SignedIn(session)
                }
                // The password is set; the account may not sign in now (disabled meanwhile).
                None => {
                    tracing::debug!(outcome = "sign_in_later", "auth password reset completed");
                    PasswordResetOutcome::SignInLater
                }
            })
        }
        PasswordReset::LinkNotValid => {
            tracing::debug!(reason = "link_not_valid", "auth password reset rejected");
            Ok(PasswordResetOutcome::LinkNotValid)
        }
        PasswordReset::PasswordRejected(rejected) => {
            tracing::debug!(reason = "password_rejected", "auth password reset rejected");
            Err(super::password_rejected(&rejected))
        }
    }
}
