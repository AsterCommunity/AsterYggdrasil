//! Activation of a self-registered account, through Forge's account flows: the activation mail
//! asked for again and the activation itself (the mailed link and the account's password, which
//! signs the account in). The periodic removal of accounts whose registration window ended runs
//! in `runtime::tasks` straight on Forge's flows.

use aster_forge_auth::flows::{Activation, RequestRefused};
use aster_forge_auth::sign_in::FirstFactor;
use aster_forge_utils::url::RequestOrigin;

use super::session::PanelSession;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// The answer to an activation.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "one outcome per request, moved straight into the response"
)]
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
    state
        .accounts()
        .flows()
        .request_activation(identifier.trim(), origin, info)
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
    let client = super::sign_in::RequestClient::of(req)?;
    match state
        .accounts()
        .flows()
        .confirm_activation(token.trim(), password, client.address(), &info)
        .await?
    {
        Activation::Activated(first_factor) => {
            Ok(match sign_in_after(state, &first_factor, &client).await? {
                Some(session) => ActivationOutcome::SignedIn(session),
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

/// Signs the account of a first factor the flows gave (an activation, a reset) in: `None` when
/// it may no longer sign in (its sessions ended, it was disabled, in between).
pub(super) async fn sign_in_after<S>(
    state: &S,
    first_factor: &FirstFactor,
    client: &super::sign_in::RequestClient,
) -> Result<Option<PanelSession>>
where
    S: SharedRuntimeState,
{
    super::sign_in::issue_panel_session(
        state,
        first_factor,
        // Forge's lock checks the account version the link was confirmed at.
        super::sign_in::FactorRecheck::Nothing,
        client,
    )
    .await
}

/// A request the flows refused before queueing it.
pub(super) fn request_refused(refused: RequestRefused) -> AsterError {
    match refused {
        RequestRefused::Malformed => {
            AsterError::validation_error("the username or address is malformed")
        }
        RequestRefused::NoPublicOrigin => AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigPublicSiteUrlRequired,
            "public_site_url must be configured before a link can be mailed",
        ),
        RequestRefused::WorkerStopped => {
            AsterError::runtime_unavailable_retryable("the mail worker is not running")
        }
        // Yggdrasil never switches password sign-in off.
        RequestRefused::Disabled => {
            AsterError::internal_error("a flow answered disabled, which Yggdrasil keeps on")
        }
    }
}
