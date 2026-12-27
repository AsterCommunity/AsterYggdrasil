//! The signed-in user of a panel request: the live session Forge's browser transport finds for
//! its access cookie or bearer token (`BrowserSessions::authenticate`: the session row and its
//! account, read by key, so a revoked or ended session or a disabled account stops at its next
//! request; with the cookie, an unsafe request must also pass the source and CSRF checks), with
//! Yggdrasil's profile row.

use actix_web::HttpRequest;
use aster_forge_auth::browser::BrowserAuth;
use aster_forge_auth::sessions::{
    AccessReviewProof, LiveRequest, PasswordChangeProof, SessionProof, SessionProofError,
};

use aster_forge_auth::tokens::Restriction;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::request::refusal_error;
use crate::services::user::account::AccountUser;
use aster_forge_middleware::browser::BrowserHeaders;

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

    /// The proof of a full session, which the account's locks take.
    ///
    /// # Errors
    ///
    /// [`AsterErrorCode::AuthPasswordChangeRequired`] or
    /// [`AsterErrorCode::AuthAccessReviewRequired`] for a restricted session.
    pub fn proof(&self) -> Result<SessionProof> {
        SessionProof::new(&self.live).map_err(Self::restriction_error)
    }

    /// The proof of a session that may change its password: a full session or one restricted
    /// to a due password change.
    ///
    /// # Errors
    ///
    /// [`AsterErrorCode::AuthAccessReviewRequired`] for a session restricted to the access
    /// review.
    pub fn password_change_proof(&self) -> Result<PasswordChangeProof> {
        PasswordChangeProof::new(&self.live).map_err(Self::restriction_error)
    }

    /// The proof of a session that may finish the access review: a full session or one
    /// restricted to the review.
    ///
    /// # Errors
    ///
    /// [`AsterErrorCode::AuthPasswordChangeRequired`] for a session restricted to a password
    /// change.
    pub fn access_review_proof(&self) -> Result<AccessReviewProof> {
        AccessReviewProof::new(&self.live).map_err(Self::restriction_error)
    }

    /// The refusal of a proof the session's restriction does not allow: the proof's error names
    /// the restriction in force.
    fn restriction_error(restricted: SessionProofError) -> AsterError {
        let SessionProofError::Restricted(restriction) = restricted;
        match restriction {
            Restriction::ReviewAccess => AsterError::auth_forbidden_code(
                AsterErrorCode::AuthAccessReviewRequired,
                "review the account's access before continuing",
            ),
            Restriction::MustChangePassword | Restriction::None => AsterError::auth_forbidden_code(
                AsterErrorCode::AuthPasswordChangeRequired,
                "change the password before continuing",
            ),
        }
    }

    /// The session's id, as the device list and the session extras key it.
    #[must_use]
    pub fn session_id(&self) -> &str {
        self.live.session().as_str()
    }
}

/// The signed-in user of `req`, on a full session: what every route of a signed-in user takes.
/// A session restricted to a password change or an access review is refused here; the few
/// routes such a session may use ([`current_session`]) make the proof they need themselves.
///
/// # Errors
///
/// [`AsterError::auth_token_invalid`] without a live session, and
/// [`AsterErrorCode::AuthPasswordChangeRequired`] or [`AsterErrorCode::AuthAccessReviewRequired`]
/// for a restricted session.
pub async fn current_user<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
) -> Result<SignedInUser> {
    let signed_in = current_session(state, req).await?;
    signed_in.proof()?;
    Ok(signed_in)
}

/// The signed-in user of `req`, whatever its session's restriction: for the routes a restricted
/// session may use (`/auth/me`, the own password change, signing out). Each makes the proof its
/// operation takes from [`SignedInUser::live`].
///
/// # Errors
///
/// [`AsterError::auth_token_invalid`] without a live session, the CSRF and forbidden answers of
/// a cookie request that failed the source or CSRF check; the database error.
pub async fn current_session<S: SharedRuntimeState>(
    state: &S,
    req: &HttpRequest,
) -> Result<SignedInUser> {
    let headers = BrowserHeaders::from_actix(req)?;
    let browser = state.accounts().browser(state.runtime_config());
    let live = match browser.authenticate(&headers.request()).await? {
        BrowserAuth::Cookie(live) | BrowserAuth::Bearer(live) => live,
        BrowserAuth::Anonymous => {
            return Err(AsterError::auth_token_invalid("no live session"));
        }
        BrowserAuth::Refused(refusal) => return Err(refusal_error(refusal)),
    };
    let account = live.account().clone();
    let profile = account_profile_repo::find_by_id(state.writer_db(), account.id().get())
        .await?
        .ok_or_else(|| AsterError::auth_token_invalid("the account has no profile"))?;
    Ok(SignedInUser {
        user: AccountUser::new(account, profile)?,
        live,
    })
}
