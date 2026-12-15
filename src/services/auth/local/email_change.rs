//! Changing one's own address, through Forge's account flows: the request (the link goes to the
//! new address), the resend, the cancel, and the confirmation, made in a signed-in session of the
//! account. The answer never tells whether the new address belongs to another account.

use aster_forge_auth::flows::{EmailChangeCancel, EmailChangeConfirmation, EmailChangeRequest};
use aster_forge_auth::sessions::SessionProof;
use aster_forge_utils::url::RequestOrigin;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;

/// What an email change request (or resend) did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EmailChangeRequested {
    /// "Confirmation sent to the new address", whatever that address's owner.
    Sent,
    /// The address is the account's own, already proven: nothing changed.
    SameAddress,
}

/// What a confirmation did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EmailChangeConfirmed {
    /// The account has the new address, proven; the former one got a notice.
    Changed,
    /// The new address was taken meanwhile: choose another. Nothing is pending any more.
    ChooseAnother,
}

fn sign_in_again() -> AsterError {
    AsterError::auth_unauthorized_code(
        AsterErrorCode::AuthSignInAgain,
        "sign in again to change your email address",
    )
}

fn link_not_valid() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthLinkNotValid,
        "the link is not valid any more",
    )
}

fn requested(answer: EmailChangeRequest) -> Result<EmailChangeRequested> {
    match answer {
        EmailChangeRequest::Sent => Ok(EmailChangeRequested::Sent),
        EmailChangeRequest::SameAddress => Ok(EmailChangeRequested::SameAddress),
        EmailChangeRequest::InvalidAddress => {
            Err(AsterError::validation_error("email address is invalid"))
        }
        EmailChangeRequest::Refused => Err(AsterError::validation_error_code(
            AsterErrorCode::AuthEmailBlocked,
            "this email address is not allowed",
        )),
        EmailChangeRequest::Limited { retry_after } => Err(AsterError::validation_error_code(
            AsterErrorCode::AuthEmailChangeLimited,
            format!(
                "too many email changes; retry in {} seconds",
                retry_after.as_secs().max(1)
            ),
        )),
        EmailChangeRequest::NothingPending => {
            Err(AsterError::record_not_found("no email change is pending"))
        }
        EmailChangeRequest::SignInAgain => Err(sign_in_again()),
    }
}

/// Asks to change the account's address to `new`: the link goes to the new address, or a
/// notice to its owner when it is another account's. Needs a recent sign-in. The link points at
/// the public origin `origin` names (the first one otherwise).
pub async fn request_email_change<S>(
    state: &S,
    proof: &SessionProof,
    new: &str,
    origin: &RequestOrigin,
    info: &AuditRequestInfo,
) -> Result<EmailChangeRequested>
where
    S: SharedRuntimeState,
{
    requested(
        state
            .accounts()
            .flows()
            .request_email_change(proof, new.trim(), origin, info)
            .await?,
    )
}

/// Mails the pending change's link again, within the resend allowance.
pub async fn resend_email_change<S>(
    state: &S,
    proof: &SessionProof,
    origin: &RequestOrigin,
    info: &AuditRequestInfo,
) -> Result<EmailChangeRequested>
where
    S: SharedRuntimeState,
{
    requested(
        state
            .accounts()
            .flows()
            .resend_email_change(proof, origin, info)
            .await?,
    )
}

/// Cancels the pending change; its link stops working. Returns whether one was pending.
pub async fn cancel_email_change<S>(
    state: &S,
    proof: &SessionProof,
    info: &AuditRequestInfo,
) -> Result<bool>
where
    S: SharedRuntimeState,
{
    match state
        .accounts()
        .flows()
        .cancel_email_change(proof, info)
        .await?
    {
        EmailChangeCancel::Cancelled => Ok(true),
        EmailChangeCancel::NothingPending => Ok(false),
        EmailChangeCancel::SignInAgain => Err(sign_in_again()),
    }
}

/// Confirms the change with its mailed link, in a signed-in session of the account.
pub async fn confirm_email_change<S>(
    state: &S,
    token: &str,
    proof: &SessionProof,
    info: &AuditRequestInfo,
) -> Result<EmailChangeConfirmed>
where
    S: SharedRuntimeState,
{
    match state
        .accounts()
        .flows()
        .confirm_email_change(token.trim(), proof, info)
        .await?
    {
        EmailChangeConfirmation::Changed => Ok(EmailChangeConfirmed::Changed),
        EmailChangeConfirmation::ChooseAnother => Ok(EmailChangeConfirmed::ChooseAnother),
        EmailChangeConfirmation::LinkNotValid => Err(link_not_valid()),
        EmailChangeConfirmation::SignInAgain => Err(sign_in_again()),
    }
}
