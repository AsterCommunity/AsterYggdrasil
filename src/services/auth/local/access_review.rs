//! Finishing the access review a password reset opens, through Forge's account flows: the reset
//! signs the account in restricted to reviewing its access; finishing the review ends the
//! account's other sessions and pending second-factor sign-ins, and this session goes on with a
//! new token pair and the restriction recomputed (a password change an administrator required
//! stays due).

use aster_forge_auth::browser::SourceChecked;
use aster_forge_auth::flows::AccessReviewFinish;
use aster_forge_auth::sessions::AccessReviewProof;

use super::session::PanelSession;
use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::runtime::accounts::token_lifetimes;
use crate::services::ops::audit::AuditRequestInfo;
use actix_web::HttpRequest;

/// Finishes the access review of the session `proof` stands for and answers this session's new
/// browser session. The lifetimes are read at the issue (#175).
///
/// # Errors
///
/// [`AsterErrorCode::AuthSignInAgain`] when the session ended meanwhile;
/// [`AsterErrorCode::AuthAccessReviewNotDue`] when no review is due (the client goes on into the
/// app); the database error.
pub async fn finish_access_review<S>(
    state: &S,
    checked: SourceChecked,
    proof: &AccessReviewProof,
    req: &HttpRequest,
) -> Result<PanelSession>
where
    S: SharedRuntimeState,
{
    let info = AuditRequestInfo::from_request(req);
    let lifetimes = token_lifetimes(state.runtime_config())?;
    match state
        .accounts()
        .flows()
        .finish_access_review(state.accounts().sessions(), proof, lifetimes, &info)
        .await?
    {
        AccessReviewFinish::Finished(issued) => {
            let session = PanelSession::issue(state, checked, issued, lifetimes)?;
            tracing::debug!(
                user_id = session.account().get(),
                "auth access review completed"
            );
            Ok(session)
        }
        AccessReviewFinish::NothingToDo => {
            tracing::debug!(reason = "not_due", "auth access review finish rejected");
            Err(AsterError::conflict_code(
                AsterErrorCode::AuthAccessReviewNotDue,
                "no access review is due",
            ))
        }
        AccessReviewFinish::SignInAgain => {
            tracing::debug!(
                reason = "sign_in_again",
                "auth access review finish rejected"
            );
            Err(AsterError::auth_unauthorized_code(
                AsterErrorCode::AuthSignInAgain,
                "sign in again to finish the review",
            ))
        }
    }
}
