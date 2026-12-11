//! The external sign-in's mail step, on Forge's external flows: an address the provider doesn't
//! vouch for is confirmed by a link mailed to it, opened (or pasted) in the browser that started
//! the sign-in. A free address creates the account, proven by its mailbox; one an account has asks
//! its owner to sign in and link (a mailbox never links).

use actix_web::HttpRequest;
use aster_forge_auth::external::sign_in::{
    BrowserProofs, MailStepConfirmation, MailStepRejection, MailStepRequest,
};

use super::sign_in::{
    domain_not_allowed, pending_link, provider_unavailable, registration_closed, start_again,
    try_again,
};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{
    AuthTokenBundle, FactorRecheck, RequestClient, issue_panel_session,
};
use crate::services::ops::audit::AuditRequestInfo;

/// What confirming the mail step ended with.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one outcome per request, moved straight into the response"
)]
pub enum MailStepOutcome {
    /// The account was created, linked and signed in.
    SignedIn {
        /// The new session.
        session: AuthTokenBundle,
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

/// Mails a link confirming `email` for the pending sign-in `pending`, started in this browser.
/// The answer is the same whether or not the address's own allowance let a mail go.
///
/// # Errors
///
/// "Start again" for a gone or other browser's sign-in, rate limited when the sign-in's allowance
/// is used up, a validation error for a malformed address, the refusal's error code, and the
/// store's error.
pub async fn request_mail_step<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    pending: &str,
    email: &str,
    browser: BrowserProofs<'_>,
) -> Result<()> {
    let link = pending_link(pending)?;
    let info = AuditRequestInfo::from_request(state, req);
    match state
        .accounts()
        .external()
        .request_email_verification(&link, browser, email.trim(), &info)
        .await?
    {
        MailStepRequest::Sent => Ok(()),
        MailStepRequest::Limited { retry_after } => Err(AsterError::rate_limited(format!(
            "too many mails for this sign-in; retry in {} seconds",
            retry_after.as_secs().max(1)
        ))),
        MailStepRequest::StartAgain => Err(start_again()),
        MailStepRequest::InvalidAddress => Err(AsterError::validation_error(
            "the address is not a valid email address",
        )),
        MailStepRequest::Refused(rejection) => Err(rejected(rejection)),
    }
}

/// Confirms the mail step with the mailed link's `token` for the pending sign-in `pending`, in
/// this browser.
///
/// # Errors
///
/// A malformed pending sign-in id ("start again"), the refusal's error code, and the store's error.
pub async fn confirm_mail_step<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
    pending: &str,
    token: &str,
    browser: BrowserProofs<'_>,
) -> Result<MailStepOutcome> {
    let link = pending_link(pending)?;
    let info = AuditRequestInfo::from_request(state, req);
    match state
        .accounts()
        .external()
        .confirm_email_verification(token.trim(), &link, browser, &info)
        .await?
    {
        MailStepConfirmation::SignedIn {
            first_factor,
            return_path,
        } => {
            let session = issue_panel_session(
                state,
                &first_factor,
                FactorRecheck::Nothing,
                &RequestClient::of(state, req),
            )
            .await?
            .ok_or_else(|| AsterError::auth_invalid_credentials("invalid credentials"))?;
            Ok(MailStepOutcome::SignedIn {
                session,
                return_path,
            })
        }
        MailStepConfirmation::SignInToLink { .. } => Ok(MailStepOutcome::SignInToLink),
        MailStepConfirmation::PasteInStartingWindow => Ok(MailStepOutcome::PasteInStartingWindow),
        MailStepConfirmation::Rejected(rejection) => Err(rejected(rejection)),
    }
}

fn rejected(rejection: MailStepRejection) -> AsterError {
    match rejection {
        MailStepRejection::ProviderUnavailable => provider_unavailable(),
        MailStepRejection::DomainNotAllowed => domain_not_allowed(),
        MailStepRejection::RegistrationClosed => registration_closed(),
        MailStepRejection::TryAgain => try_again(),
        // The identity was linked meanwhile (sign in with the provider again), or the provider
        // changed during the step: either way the sign-in starts again.
        MailStepRejection::SignInWithProviderAgain | MailStepRejection::ProviderChanged => {
            start_again()
        }
    }
}
