//! The signed-in user's panel sessions: the token bundle a sign-in or refresh hands out, and the
//! device list with its revocations. Forge's session table holds the sessions
//! (`Sessions::list_in`, `revoke_in`, `revoke_others_in`); `auth_session_extras` adds the client
//! and last activity the list shows. Launcher (bearer) sessions are not panel devices and are
//! left out.

use std::cmp::Reverse;

use actix_web::HttpRequest;
use aster_forge_api::{CursorPage, DateTimeStringCursor};
use aster_forge_auth::AuthConnection;
use aster_forge_auth::SessionId;
use aster_forge_auth::accounts::Account;
use aster_forge_auth::browser::BrowserSession;
use aster_forge_auth::cookies::{Answered, CookieIntent};
use aster_forge_auth::sessions::{
    IssuedSession, Recency, Revocation, SessionCredential, SessionInfo, SessionLock,
};
use aster_forge_auth::tokens::{Restriction, TokenLifetimes};
use aster_forge_db::transaction::with_transaction;
use chrono::{DateTime, Utc};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::signed_in::SignedInUser;
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::auth_session_extra_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{AccountRuntimeState, RuntimeConfigRuntimeState, SharedRuntimeState};
use crate::services::ops::audit;

/// How many ended sessions one cleanup run deletes at most.
const CLEANUP_BATCH: std::num::NonZeroU32 = std::num::NonZeroU32::MIN.saturating_add(999);

#[derive(Debug, Clone, Copy, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
/// Session state carried by a token pair: normal authentication or a
/// restricted session that may only finish one step first.
pub enum AuthTokenStatus {
    /// Full access session.
    Authenticated,
    /// Restricted session issued when a password change is due; only the
    /// password change, the current user and signing out accept it.
    PasswordChangeRequired,
    /// Restricted session whose user must review the account's other ways in
    /// (after a password reset) before anything else.
    AccessReviewRequired,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// What a sign-in or refresh tells the client; the tokens themselves travel in cookies.
pub struct AuthTokenResponse {
    /// Access token lifetime in seconds.
    pub expires_in: u64,
    /// Whether this is a full session or a restricted one.
    pub status: AuthTokenStatus,
}

/// A browser session a sign-in or a refresh started: the cookies Forge's transport sets (the
/// tokens never leave Forge) and what the client is told.
#[derive(Debug)]
pub struct PanelSession {
    session: Answered<BrowserSession>,
    expires_in: u64,
}

impl PanelSession {
    /// The browser session of `issued`, its access token living `lifetimes.access`.
    ///
    /// # Errors
    ///
    /// The store's clock error.
    pub(crate) fn issue<S: AccountRuntimeState + RuntimeConfigRuntimeState>(
        state: &S,
        issued: IssuedSession,
        lifetimes: TokenLifetimes,
    ) -> Result<Self> {
        let session = state
            .accounts()
            .browser(state.runtime_config())
            .issue(issued)?;
        Ok(Self::of(session, lifetimes))
    }

    /// A rotated session's answer.
    pub(crate) const fn of(session: Answered<BrowserSession>, lifetimes: TokenLifetimes) -> Self {
        Self {
            session,
            expires_in: lifetimes.access.as_secs(),
        }
    }

    /// The account the session is of.
    #[must_use]
    pub const fn account(&self) -> &Account {
        self.session.answer.account()
    }

    /// The cookies to set on the response.
    #[must_use]
    pub fn cookies(&self) -> &[CookieIntent] {
        &self.session.cookies
    }

    /// The client-safe answer: the access token's lifetime and the session's restriction.
    #[must_use]
    pub fn response(&self) -> AuthTokenResponse {
        AuthTokenResponse {
            expires_in: self.expires_in,
            status: AuthTokenStatus::of(self.session.answer.restriction()),
        }
    }
}

impl AuthTokenStatus {
    /// The status of a session with `restriction`.
    #[must_use]
    pub const fn of(restriction: Restriction) -> Self {
        match restriction {
            Restriction::None => Self::Authenticated,
            Restriction::MustChangePassword => Self::PasswordChangeRequired,
            Restriction::ReviewAccess => Self::AccessReviewRequired,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// One live panel session as shown in the account "active sessions" list.
pub struct AuthSessionInfo {
    /// Session id used when revoking this session.
    pub id: String,
    /// Whether this is the session of the request that lists it.
    pub is_current: bool,
    /// Client user agent captured at sign-in or the last refresh.
    pub user_agent: Option<String>,
    /// Client address captured at sign-in or the last refresh.
    pub ip_address: Option<String>,
    /// When the session was created.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTime<Utc>,
    /// The sign-in or the last refresh.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub last_seen_at: DateTime<Utc>,
    /// When the session ends unless refreshed.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub refresh_expires_at: DateTime<Utc>,
}

/// Lists the user's live panel sessions, most recently seen first, paginated by
/// `(last_seen_at, id)` descending; `limit` is clamped to 1..=100.
///
/// # Errors
///
/// The store's or the repository's database error.
pub async fn list_sessions_cursor<S: SharedRuntimeState>(
    state: &S,
    signed_in: &SignedInUser,
    limit: u64,
    cursor: Option<(DateTime<Utc>, String)>,
) -> Result<CursorPage<AuthSessionInfo, DateTimeStringCursor>> {
    let limit = limit.clamp(1, 100);
    let sessions: Vec<SessionInfo> = state
        .accounts()
        .sessions()
        .list_in(state.reader_db(), signed_in.user().account_id())
        .await?
        .into_iter()
        .filter(|session| session.credential == SessionCredential::Browser)
        .collect();
    let ids: Vec<&str> = sessions
        .iter()
        .map(|session| session.session.as_str())
        .collect();
    let mut extras = auth_session_extra_repo::find_by_session_ids(state.reader_db(), &ids).await?;
    let mut items: Vec<AuthSessionInfo> = sessions
        .into_iter()
        .map(|session| {
            let id = session.session.as_str().to_owned();
            let extra = extras.remove(&id);
            AuthSessionInfo {
                is_current: id == signed_in.session_id(),
                user_agent: extra.as_ref().and_then(|extra| extra.user_agent.clone()),
                ip_address: extra.as_ref().and_then(|extra| extra.ip_address.clone()),
                last_seen_at: extra.map_or(session.signed_in_at, |extra| extra.last_seen_at),
                created_at: session.created_at,
                refresh_expires_at: session.refresh_expires_at,
                id,
            }
        })
        .collect();
    items.sort_by_key(|item| Reverse((item.last_seen_at, item.id.clone())));
    let total = aster_forge_utils::numbers::usize_to_u64(items.len(), "session count")?;
    let page_size = aster_forge_utils::numbers::u64_to_usize(limit, "session page size")?;
    let mut page: Vec<AuthSessionInfo> = items
        .into_iter()
        .filter(|item| {
            cursor.as_ref().is_none_or(|(seen, id)| {
                (item.last_seen_at, item.id.as_str()) < (*seen, id.as_str())
            })
        })
        .take(page_size.saturating_add(1))
        .collect();
    let has_more = page.len() > page_size;
    page.truncate(page_size);
    let next_cursor = has_more
        .then(|| page.last())
        .flatten()
        .map(|item| DateTimeStringCursor {
            value: item.last_seen_at,
            id: item.id.clone(),
        });
    Ok(CursorPage::new(page, total, limit, next_cursor))
}

/// Revokes one of the user's sessions by id, under the account's lock taken for the request's
/// own session, and writes a user audit entry. Returns whether the revoked session is the
/// request's own, so the route layer can clear cookies.
///
/// # Errors
///
/// [`AsterErrorCode::AuthSessionNotFound`] for an id that is not a live session of the user,
/// [`AsterError::auth_token_invalid`] when the request's own session ended meanwhile, and the
/// database error.
pub async fn revoke_session<S: SharedRuntimeState>(
    state: &S,
    signed_in: &SignedInUser,
    session_id: &str,
    req: &HttpRequest,
) -> Result<bool> {
    let not_found = || {
        AsterError::record_not_found_code(
            AsterErrorCode::AuthSessionNotFound,
            format!("auth session '{session_id}'"),
        )
    };
    let target = SessionId::new(session_id).map_err(|_invalid| not_found())?;
    let proof = signed_in.proof()?;
    let kernel = state.accounts();
    let revocation = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Revocation> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, &proof, Recency::Any)
                .await?
            else {
                return Err(AsterError::auth_token_invalid("the session ended"));
            };
            Ok(kernel.sessions().revoke_in(held.held(), &target).await?)
        },
    )
    .await?;
    if revocation == Revocation::NotLive {
        return Err(not_found());
    }
    let revoked_current = session_id == signed_in.session_id();
    let user_id = signed_in.user().id();
    let audit_ctx = audit::AuditContext::from_request(req, user_id);
    audit::log_with_details(
        state,
        &audit_ctx,
        audit::AuditAction::UserRevokeSession,
        audit::AuditEntityType::AuthSession,
        None,
        Some(session_id),
        || {
            audit::details(audit::AuthSessionAuditDetails {
                session_id: Some(session_id),
                removed: None,
                revoked_current: Some(revoked_current),
            })
        },
    )
    .await;
    tracing::debug!(user_id, revoked_current, "auth session revoked");
    Ok(revoked_current)
}

/// Revokes every other panel session of the user, keeping the request's own (launcher sessions
/// stay), and writes a user audit entry. Returns how many were revoked.
///
/// # Errors
///
/// [`AsterError::auth_token_invalid`] when the request's own session ended meanwhile, and the
/// database error.
pub async fn revoke_other_sessions<S: SharedRuntimeState>(
    state: &S,
    signed_in: &SignedInUser,
    req: &HttpRequest,
) -> Result<u64> {
    let proof = signed_in.proof()?;
    let kernel = state.accounts();
    let removed = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<u64> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, &proof, Recency::Any)
                .await?
            else {
                return Err(AsterError::auth_token_invalid("the session ended"));
            };
            Ok(kernel.sessions().revoke_others_in(&held).await?)
        },
    )
    .await?;
    let user_id = signed_in.user().id();
    let audit_ctx = audit::AuditContext::from_request(req, user_id);
    audit::log_with_details(
        state,
        &audit_ctx,
        audit::AuditAction::UserRevokeOtherSessions,
        audit::AuditEntityType::AuthSession,
        None,
        None,
        || {
            audit::details(audit::AuthSessionAuditDetails {
                session_id: None,
                removed: Some(removed),
                revoked_current: Some(false),
            })
        },
    )
    .await;
    tracing::debug!(user_id, removed, "other auth sessions revoked");
    Ok(removed)
}

/// Deletes ended sessions (revoked or expired) and expired pending sign-ins, at most
/// [`CLEANUP_BATCH`] of each per run; their extras go with them. Returns how many rows were
/// deleted; for the cleanup task.
///
/// # Errors
///
/// The store's database error; batches deleted before it stay deleted.
pub async fn cleanup_expired_auth_sessions<S: AccountRuntimeState>(state: &S) -> Result<u64> {
    Ok(state
        .accounts()
        .sessions()
        .delete_expired(CLEANUP_BATCH)
        .await?)
}
