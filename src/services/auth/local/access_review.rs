//! Finishing the access review a password reset opens, through Forge's account flows: the reset
//! signs the account in restricted to reviewing its access; finishing the review ends the
//! account's other sessions and pending second-factor sign-ins, and this session goes on with a
//! new token pair and the restriction recomputed (a password change an administrator required
//! stays due).
//!
//! TODO(forge-689): written against the planned `AccountFlows::finish_access_review`
//! (AsterForge #689, PR #700); it compiles once the consumer has it.

use aster_forge_auth::sessions::AccessReviewProof;

use super::session::AuthTokenBundle;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use actix_web::HttpRequest;

/// Finishes the access review of the session `proof` stands for and answers this session's new
/// token pair. The lifetimes are read at the issue (#175).
///
/// TODO(forge-689): compile stub (lead plan Revision 14), never shipped: it answers
/// "unavailable" until `AccountFlows::finish_access_review` is on the consumer; the flow call
/// written against it is on PR4b's branch. There, `AccessReviewFinish::NotTheResetSession`
/// (AsterForge #700) answers 409 `AsterErrorCode::AuthAccessReviewNotResetSession`; nothing changes.
///
/// # Errors
///
/// Always "unavailable" for now.
pub async fn finish_access_review<S>(
    _state: &S,
    _proof: &AccessReviewProof,
    _req: &HttpRequest,
) -> Result<AuthTokenBundle>
where
    S: SharedRuntimeState,
{
    Err(AsterError::runtime_unavailable_retryable(
        "finishing the access review is unavailable until AsterForge #689",
    ))
}
