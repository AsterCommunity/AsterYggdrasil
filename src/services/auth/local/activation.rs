//! Activation of a self-registered account, through Forge's account flows: the activation mail
//! asked for again, the activation itself (the mailed link and the account's password, which
//! signs the account in), and the removal of accounts whose registration window ended.

use std::num::NonZeroU32;

use aster_forge_auth::flows::{Activation, Removed, RequestRefused};
use aster_forge_auth::sign_in::FirstFactor;

use super::session::AuthTokenBundle;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// The answer to an activation.
#[derive(Debug)]
pub enum ActivationOutcome {
    /// Activated and signed in.
    SignedIn(AuthTokenBundle),
    /// The link is unknown, used, expired or superseded, or the account no longer takes it.
    LinkNotValid,
}

/// Asks for the activation mail again, for an account named by its username or address. The
/// answer is the same whether such an account awaits activation or not; Forge's worker mails
/// the link (the live one again, or a new one) within the resend allowance.
///
/// # Errors
///
/// A malformed identifier is a validation error; a stopped mail worker is retryable.
pub fn request_activation<S>(state: &S, identifier: &str, info: AuditRequestInfo) -> Result<()>
where
    S: SharedRuntimeState,
{
    state
        .accounts()
        .flows()
        .request_activation(identifier.trim(), info)
        .map_err(request_refused)
}

/// Activates an account with its mailed link and its password, then signs it in. A wrong
/// password counts toward the sign-in backoff and is audited by Forge.
pub async fn confirm_activation<S>(
    state: &S,
    token: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<ActivationOutcome>
where
    S: SharedRuntimeState,
{
    let info = AuditRequestInfo::from_request(req);
    // The sign-in backoff counts a wrong password against the same source as a sign-in.
    let source = super::sign_in::RequestClient::of(state, req).backoff_source()?;
    match state
        .accounts()
        .flows()
        .confirm_activation(token.trim(), password, source, &info)
        .await?
    {
        Activation::Activated(first_factor) => {
            Ok(match sign_in_after(state, &first_factor, req).await? {
                Some(bundle) => ActivationOutcome::SignedIn(bundle),
                // The account's sessions ended between the activation and the sign-in.
                None => ActivationOutcome::LinkNotValid,
            })
        }
        Activation::LinkNotValid => Ok(ActivationOutcome::LinkNotValid),
        Activation::WrongPassword => Err(AsterError::auth_invalid_credentials(
            "invalid username or password",
        )),
        Activation::Backoff { retry_after } => Err(AsterError::rate_limited(format!(
            "too many attempts; retry in {} seconds",
            retry_after.as_secs().max(1)
        ))),
        // Yggdrasil never switches password sign-in off.
        Activation::ActivatedSignInAnotherWay => Err(AsterError::internal_error(
            "activation answered without password sign-in, which Yggdrasil keeps on",
        )),
    }
}

/// Removes up to `limit` accounts whose registration window ended without an activation, with
/// their profile rows, and frees the names they held. The periodic upkeep task calls it.
pub async fn remove_unactivated_accounts<S>(state: &S, limit: NonZeroU32) -> Result<Removed>
where
    S: SharedRuntimeState,
{
    let removed = state.accounts().flows().delete_unactivated(limit).await?;
    tracing::debug!(
        holds = removed.holds,
        accounts = removed.accounts,
        "removed unactivated registrations"
    );
    Ok(removed)
}

/// Signs the account of a first factor the flows gave (an activation, a reset) in: `None` when
/// it may no longer sign in (its sessions ended, it was disabled, in between).
pub(super) async fn sign_in_after<S>(
    state: &S,
    first_factor: &FirstFactor,
    req: &HttpRequest,
) -> Result<Option<AuthTokenBundle>>
where
    S: SharedRuntimeState,
{
    super::sign_in::issue_panel_session(
        state,
        first_factor,
        &super::sign_in::RequestClient::of(state, req),
    )
    .await
}

/// A request the flows refused before queueing it.
pub(super) fn request_refused(refused: RequestRefused) -> AsterError {
    match refused {
        RequestRefused::Malformed => {
            AsterError::validation_error("the username or address is malformed")
        }
        RequestRefused::WorkerStopped => {
            AsterError::runtime_unavailable_retryable("the mail worker is not running")
        }
        // Yggdrasil never switches password sign-in off.
        RequestRefused::Disabled => {
            AsterError::internal_error("a flow answered disabled, which Yggdrasil keeps on")
        }
    }
}
