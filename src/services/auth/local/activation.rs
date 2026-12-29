//! Activation of a self-registered account, through Forge's account flows: the activation mail
//! asked for again and the activation itself (the mailed link and the account's password, which
//! signs the account in). The periodic removal of accounts whose registration window ended runs
//! in `runtime::tasks` straight on Forge's flows.

use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::flows::{Activation, RequestRefused};
use aster_forge_utils::url::RequestOrigin;

use super::session::PanelSession;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// The answer to an activation.
#[derive(Debug)]
pub enum ActivationOutcome {
    /// Activated and signed in.
    SignedIn(PanelSession),
    /// The link is unknown, used, expired or superseded, or the account no longer takes it.
    LinkNotValid,
}

/// Asks for the activation mail again, for an account named by its username or address. The
/// answer is the same whether such an account awaits activation or not; Forge's worker mails
/// the link (the live one again, or a new one) within the resend allowance, pointing at the
/// public origin `origin` names (the first one otherwise).
///
/// # Errors
///
/// A malformed identifier is a validation error; a stopped mail worker is retryable.
pub fn request_activation<S>(
    state: &S,
    identifier: &str,
    origin: &RequestOrigin,
    info: AuditRequestInfo,
) -> Result<()>
where
    S: SharedRuntimeState,
{
    let result = state
        .accounts()
        .flows()
        .request_activation(identifier.trim(), origin, info)
        .map_err(request_refused);
    if result.is_ok() {
        tracing::debug!("auth activation mail requested");
    }
    result
}

/// Activates an account with its mailed link and its password, then signs it in, on a request
/// whose source was `checked`. A wrong password counts toward the sign-in backoff and is audited
/// by Forge.
pub async fn confirm_activation<S>(
    state: &S,
    checked: SourceChecked,
    token: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<ActivationOutcome>
where
    S: SharedRuntimeState,
{
    let info = AuditRequestInfo::from_request(req);
    // The sign-in backoff counts a wrong password against the same source as a sign-in.
    let client = super::sign_in::RequestClient::of(req)?;
    match state
        .accounts()
        .flows()
        .confirm_activation(token.trim(), password, client.address(), &info)
        .await?
    {
        Activation::Activated(first_factor) => {
            // Forge's lock checks the account version the link was confirmed at.
            let session = super::sign_in::issue_panel_session(
                state,
                checked,
                &first_factor,
                super::sign_in::FactorRecheck::Nothing,
                &client,
            )
            .await?;
            Ok(match session {
                Some(session) => {
                    tracing::debug!(
                        user_id = session.account().get(),
                        outcome = "signed_in",
                        "auth activation completed"
                    );
                    ActivationOutcome::SignedIn(session)
                }
                // The account's sessions ended between the activation and the sign-in.
                None => {
                    tracing::debug!(
                        outcome = "link_not_valid",
                        "auth activation completed without sign-in"
                    );
                    ActivationOutcome::LinkNotValid
                }
            })
        }
        Activation::LinkNotValid => {
            tracing::debug!(reason = "link_not_valid", "auth activation rejected");
            Ok(ActivationOutcome::LinkNotValid)
        }
        Activation::WrongPassword => {
            tracing::debug!(reason = "wrong_password", "auth activation rejected");
            Err(AsterError::auth_invalid_credentials(
                "invalid username or password",
            ))
        }
        Activation::Backoff { retry_after } => {
            tracing::debug!(reason = "backoff", "auth activation rejected");
            Err(AsterError::rate_limited(format!(
                "too many attempts; retry in {} seconds",
                retry_after.as_secs().max(1)
            )))
        }
        // Yggdrasil never switches password sign-in off.
        Activation::ActivatedSignInAnotherWay => {
            tracing::debug!(reason = "sign_in_disabled", "auth activation rejected");
            Err(AsterError::internal_error(
                "activation answered without password sign-in, which Yggdrasil keeps on",
            ))
        }
    }
}

/// A request the flows refused before queueing it.
fn request_refused_class(refused: &RequestRefused) -> &'static str {
    match refused {
        RequestRefused::Malformed => "malformed",
        RequestRefused::NoPublicOrigin => "no_public_origin",
        RequestRefused::WorkerStopped => "worker_stopped",
        RequestRefused::Full => "queue_full",
        RequestRefused::Disabled => "disabled",
    }
}

pub(super) fn request_refused(refused: RequestRefused) -> AsterError {
    tracing::debug!(
        reason = request_refused_class(&refused),
        "auth mailed-link request rejected"
    );
    match refused {
        RequestRefused::Malformed => AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::AuthIdentifierInvalid,
            "the username or address is malformed",
        ),
        RequestRefused::NoPublicOrigin => AsterError::public_site_url_required(),
        RequestRefused::WorkerStopped => {
            AsterError::runtime_unavailable_retryable("the mail worker is not running")
        }
        // A full deferred queue answers retryable too (Forge #946): the request was not
        // queued, and asking again later is the fix.
        RequestRefused::Full => {
            AsterError::runtime_unavailable_retryable("the mail queue is full; try again shortly")
        }
        // Yggdrasil never switches password sign-in off.
        RequestRefused::Disabled => {
            AsterError::internal_error("a flow answered disabled, which Yggdrasil keeps on")
        }
    }
}
