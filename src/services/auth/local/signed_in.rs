//! The signed-in user of a panel request: the live session Forge finds for its access token
//! (`Sessions::live`: the session row and its account, read by key, so a revoked or ended session
//! or a disabled account stops at its next request), with Yggdrasil's profile row.

use actix_web::HttpRequest;
use aster_forge_auth::sessions::{LiveRequest, SessionProof};
use aster_forge_auth::tokens::Restriction;

use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::request::access_token;
use crate::services::user::account::AccountUser;

/// A request's signed-in user and its live session.
#[derive(Debug)]
pub struct SignedInUser {
    user: AccountUser,
    live: LiveRequest,
}

impl SignedInUser {
    /// The user.
    #[must_use]
    pub const fn user(&self) -> &AccountUser {
        &self.user
    }

    /// The user, owned.
    #[must_use]
    pub fn into_user(self) -> AccountUser {
        self.user
    }

    /// The live session, for the proofs Forge's locks take ([`SessionProof::new`]).
    #[must_use]
    pub const fn live(&self) -> &LiveRequest {
        &self.live
    }

    /// The session's proof of a signed-in user.
    ///
    /// # Errors
    ///
    /// [`AsterError::auth_token_invalid`] for a session that is not a panel sign-in.
    pub fn proof(&self) -> Result<SessionProof> {
        SessionProof::new(&self.live)
            .map_err(|error| AsterError::auth_token_invalid(format!("session proof: {error}")))
    }

    /// The session's id, as the device list and the session extras key it.
    #[must_use]
    pub fn session_id(&self) -> &str {
        self.live.session().as_str()
    }
}

/// The signed-in user of `req`. A session restricted to a password change is accepted only on
/// the routes that make it ([`super::token_scope`]).
///
/// # Errors
///
/// [`AsterError::auth_token_invalid`] without a live session, and
/// [`AsterError::auth_forbidden`] for a restricted session on another route.
pub async fn current_user<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
) -> Result<SignedInUser> {
    let token = access_token(req).ok_or_else(|| AsterError::auth_token_invalid("missing token"))?;
    let signed_in = current_user_from_token(state, &token).await?;
    if signed_in.live.restriction() != Restriction::None
        && !super::token_scope::password_change_request_allowed(req)
    {
        return Err(AsterError::auth_forbidden(
            "this session may only change the password",
        ));
    }
    Ok(signed_in)
}

/// The signed-in user of an access token, whatever its restriction.
///
/// # Errors
///
/// [`AsterError::auth_token_invalid`] without a live session; the database error.
pub async fn current_user_from_token<S: SharedRuntimeState>(
    state: &S,
    token: &str,
) -> Result<SignedInUser> {
    let live = state
        .accounts()
        .sessions()
        .live(token)
        .await?
        .ok_or_else(|| AsterError::auth_token_invalid("the session is not live"))?;
    let account = live.account().clone();
    let profile = account_profile_repo::find_by_id(state.writer_db(), account.id().get())
        .await?
        .ok_or_else(|| AsterError::auth_token_invalid("the account has no profile"))?;
    Ok(SignedInUser {
        user: AccountUser::new(account, profile)?,
        live,
    })
}
