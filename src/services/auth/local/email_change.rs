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

/// What a cancellation did. Cancelling is idempotent: nothing pending is not an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct EmailChangeCancelled {
    /// Whether a change was pending and is not any more; `false` when none was.
    pub cancelled: bool,
}

/// What a confirmation did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EmailChangeConfirmed {
    /// The account has the new address, proven; the former one got a notice.
    Changed,
    /// The link was for the account's own address: it is proven now and unchanged, and no notice
    /// went out.
    Proven,
    /// The new address was taken meanwhile: choose another. Nothing is pending any more.
    ChooseAnother,
}

fn sign_in_again() -> AsterError {
    AsterError::auth_unauthorized_code(
        AsterErrorCode::AuthSignInAgain,
        "sign in again to change your email address",
    )
}

/// A request for a new address from a session that signed in too long ago (or ended): the client
/// confirms it's the user (`/auth/reverify`) and asks again.
fn recent_sign_in_required() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::AuthRecentSignInRequired,
        "confirm it's you to change your email address",
    )
}

fn link_not_valid() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthLinkNotValid,
        "the link is not valid any more",
    )
}

/// The answer to a request or a resend; `on_sign_in_again` answers Forge's `SignInAgain`, which
/// for a new address means a sign-in older than the recent window, and for a resend an ended
/// session.
fn requested(
    answer: EmailChangeRequest,
    on_sign_in_again: fn() -> AsterError,
) -> Result<EmailChangeRequested> {
    match answer {
        EmailChangeRequest::Sent => {
            tracing::debug!(outcome = "sent", "auth email change send completed");
            Ok(EmailChangeRequested::Sent)
        }
        EmailChangeRequest::SameAddress => {
            tracing::debug!(outcome = "same_address", "auth email change send completed");
            Ok(EmailChangeRequested::SameAddress)
        }
        EmailChangeRequest::InvalidAddress => {
            tracing::debug!(
                reason = "invalid_address",
                "auth email change request rejected"
            );
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthEmailInvalid,
                "email address is invalid",
            ))
        }
        EmailChangeRequest::Refused => {
            tracing::debug!(
                reason = "address_refused",
                "auth email change request rejected"
            );
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthEmailBlocked,
                "this email address is not allowed",
            ))
        }
        EmailChangeRequest::Limited { retry_after } => {
            tracing::debug!(reason = "limited", "auth email change request rejected");
            Err(AsterError::validation_error_code(
                AsterErrorCode::AuthEmailChangeLimited,
                format!(
                    "too many email changes; retry in {} seconds",
                    retry_after.as_secs().max(1)
                ),
            ))
        }
        EmailChangeRequest::NothingPending => {
            tracing::debug!(
                reason = "nothing_pending",
                "auth email change request rejected"
            );
            Err(AsterError::record_not_found_code(
                AsterErrorCode::AuthEmailChangeNotPending,
                "no email change is pending",
            ))
        }
        EmailChangeRequest::SignInAgain => {
            tracing::debug!(
                reason = "sign_in_again",
                "auth email change request rejected"
            );
            Err(on_sign_in_again())
        }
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
        recent_sign_in_required,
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
        sign_in_again,
    )
}

/// Cancels the pending change; its link stops working. Says whether one was pending.
pub async fn cancel_email_change<S>(
    state: &S,
    proof: &SessionProof,
    info: &AuditRequestInfo,
) -> Result<EmailChangeCancelled>
where
    S: SharedRuntimeState,
{
    match state
        .accounts()
        .flows()
        .cancel_email_change(proof, info)
        .await?
    {
        EmailChangeCancel::Cancelled => {
            tracing::debug!(outcome = "cancelled", "auth email change cancel completed");
            Ok(EmailChangeCancelled { cancelled: true })
        }
        EmailChangeCancel::NothingPending => {
            tracing::debug!(
                outcome = "nothing_pending",
                "auth email change cancel completed"
            );
            Ok(EmailChangeCancelled { cancelled: false })
        }
        EmailChangeCancel::SignInAgain => {
            tracing::debug!(
                reason = "sign_in_again",
                "auth email change cancel rejected"
            );
            Err(sign_in_again())
        }
    }
}

/// Confirms the change with its mailed link, in a signed-in session of the account: a link to a
/// new address changes the address ([`EmailChangeConfirmed::Changed`]); a link to the account's
/// own address, asked for to prove an unproven one, proves it ([`EmailChangeConfirmed::Proven`]).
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
        EmailChangeConfirmation::Changed => {
            tracing::debug!(outcome = "changed", "auth email change confirm completed");
            Ok(EmailChangeConfirmed::Changed)
        }
        EmailChangeConfirmation::Proven => {
            tracing::debug!(outcome = "proven", "auth email change confirm completed");
            Ok(EmailChangeConfirmed::Proven)
        }
        EmailChangeConfirmation::ChooseAnother => {
            tracing::debug!(
                outcome = "choose_another",
                "auth email change confirm completed"
            );
            Ok(EmailChangeConfirmed::ChooseAnother)
        }
        EmailChangeConfirmation::LinkNotValid => {
            tracing::debug!(
                reason = "link_not_valid",
                "auth email change confirm rejected"
            );
            Err(link_not_valid())
        }
        EmailChangeConfirmation::SignInAgain => {
            tracing::debug!(
                reason = "sign_in_again",
                "auth email change confirm rejected"
            );
            Err(sign_in_again())
        }
    }
}
