//! The external sign-in's mail step, on Forge's external flows: an address the provider doesn't
//! vouch for is confirmed by a link mailed to it, opened (or pasted) in the browser that started
//! the sign-in. A free address creates the account, proven by its mailbox; one an account has asks
//! its owner to sign in and link (a mailbox never links). Every answer carries the cookies Forge
//! cleared (a spent or gone sign-in's), refusals included. Forge refuses the request with
//! `mail.not_configured`, writing nothing, while mail delivery is not configured.

use actix_web::HttpRequest;
use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::cookies::{Answered, CookieHeaders};
use aster_forge_auth::external::sign_in::{
    MailStepConfirmation, MailStepRejection, MailStepRequest,
};

use super::sign_in::{
    domain_not_allowed, pending_answer, provider_unavailable, registration_closed, start_again,
    try_again,
};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{
    FactorRecheck, PanelSession, RequestClient, issue_panel_session,
};
use crate::services::auth::request::request_origin;
use crate::services::ops::audit::AuditRequestInfo;

/// What confirming the mail step ended with.
#[derive(Debug)]
pub enum MailStepOutcome {
    /// The account was created, linked and signed in.
    SignedIn {
        /// The new session.
        session: PanelSession,
        /// Where the browser goes after.
        return_path: String,
    },
    /// An account has the address: its owner signs in, then links on the link page with the same
    /// pending sign-in.
    SignInToLink,
    /// The link was opened in another browser, or it or its sign-in is gone: paste it in the window
    /// where the sign-in started.
    PasteInStartingWindow,
}

/// Mails a link confirming `email` for the pending sign-in `pending`, started in this browser
/// (`cookies`). The answer is the same whether or not the address's own allowance let a mail go;
/// the link points at the public origin the request came in on.
///
/// # Errors
///
/// The outer error is a failure (the stores, no public origin to link to), or
/// `mail.not_configured` while mail delivery is not configured: nothing is written then. The
/// answer's own error is "start again" for a malformed, gone or other browser's sign-in, rate
/// limited when the sign-in's allowance is used up, a validation error for a malformed address,
/// or the refusal's error code.
pub async fn request_mail_step<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    pending: &str,
    email: &str,
    cookies: CookieHeaders<'_>,
) -> Result<Answered<Result<()>>> {
    let link = match pending_answer(pending) {
        Ok(link) => link,
        Err(refused) => return Ok(refused),
    };
    let info = AuditRequestInfo::from_request(req);
    let requested = state
        .accounts()
        .external()
        .request_email_verification(&link, cookies, email.trim(), &request_origin(req)?, &info)
        .await?;
    let answer = match requested.answer {
        MailStepRequest::Sent => {
            tracing::debug!(outcome = "sent", "external auth mail step requested");
            Ok(())
        }
        MailStepRequest::Limited { retry_after } => {
            tracing::debug!(reason = "limited", "external auth mail step rejected");
            Err(AsterError::rate_limited(format!(
                "too many mails for this sign-in; retry in {} seconds",
                retry_after.as_secs().max(1)
            )))
        }
        MailStepRequest::StartAgain => {
            tracing::debug!(reason = "start_again", "external auth mail step rejected");
            Err(start_again())
        }
        MailStepRequest::InvalidAddress => {
            tracing::debug!(
                reason = "invalid_address",
                "external auth mail step rejected"
            );
            Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::AuthEmailInvalid,
                "the address is not a valid email address",
            ))
        }
        MailStepRequest::Refused(rejection) => {
            tracing::debug!(
                reason = "provider_refusal",
                "external auth mail step rejected"
            );
            Err(rejected(rejection))
        }
    };
    Ok(Answered {
        answer,
        cookies: requested.cookies,
    })
}

/// Confirms the mail step with the mailed link's `token` for the pending sign-in `pending`, in
/// this browser (`cookies`), on a request whose source was `checked`: a confirmation that signs
/// in issues its session with it.
///
/// # Errors
///
/// The outer error is a failure (the stores). The answer's own error is "start again" for a
/// malformed pending sign-in id, or the refusal's error code.
pub async fn confirm_mail_step<S: SharedRuntimeState>(
    state: &S,
    checked: SourceChecked,
    req: &HttpRequest,
    pending: &str,
    token: &str,
    cookies: CookieHeaders<'_>,
) -> Result<Answered<Result<MailStepOutcome>>> {
    let link = match pending_answer(pending) {
        Ok(link) => link,
        Err(refused) => return Ok(refused),
    };
    let info = AuditRequestInfo::from_request(req);
    let confirmed = state
        .accounts()
        .external()
        .confirm_email_verification(token.trim(), &link, cookies, &info)
        .await?;
    let answer = match confirmed.answer {
        MailStepConfirmation::SignedIn {
            first_factor,
            return_path,
        } => {
            let session = issue_panel_session(
                state,
                checked,
                &first_factor,
                FactorRecheck::Nothing,
                &RequestClient::of(req)?,
            )
            .await?
            .ok_or_else(|| {
                tracing::debug!(
                    reason = "sign_in_unavailable",
                    "external auth mail step confirm rejected"
                );
                AsterError::auth_invalid_credentials("invalid credentials")
            })?;
            tracing::debug!(
                user_id = session.account().get(),
                outcome = "signed_in",
                "external auth mail step confirmed"
            );
            Ok(MailStepOutcome::SignedIn {
                session,
                return_path,
            })
        }
        MailStepConfirmation::SignInToLink { .. } => {
            tracing::debug!(
                outcome = "sign_in_to_link",
                "external auth mail step confirmed"
            );
            Ok(MailStepOutcome::SignInToLink)
        }
        MailStepConfirmation::PasteInStartingWindow => {
            tracing::debug!(
                outcome = "paste_in_starting_window",
                "external auth mail step confirmed"
            );
            Ok(MailStepOutcome::PasteInStartingWindow)
        }
        MailStepConfirmation::Rejected(rejection) => {
            tracing::debug!(
                reason = "provider_refusal",
                "external auth mail step confirm rejected"
            );
            Err(rejected(rejection))
        }
    };
    Ok(Answered {
        answer,
        cookies: confirmed.cookies,
    })
}

fn rejected(rejection: MailStepRejection) -> AsterError {
    match rejection {
        MailStepRejection::ProviderUnavailable => provider_unavailable(),
        MailStepRejection::DomainNotAllowed => domain_not_allowed(),
        MailStepRejection::RegistrationClosed => registration_closed(),
        // Forge refuses the request while mail delivery is not configured, before it writes a
        // flow row or mails a link.
        MailStepRejection::MailUnavailable => AsterError::mail_not_configured(
            "configure mail delivery before confirming an email address by mail",
        ),
        MailStepRejection::TryAgain => try_again(),
        // The identity was linked meanwhile (sign in with the provider again), or the provider
        // changed during the step: either way the sign-in starts again.
        MailStepRejection::SignInWithProviderAgain | MailStepRejection::ProviderChanged => {
            start_again()
        }
    }
}
