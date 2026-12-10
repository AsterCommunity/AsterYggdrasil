//! Local authentication and session service.

use super::login::{optional_refresh_jti_from_token, refresh_jti_from_token};
use super::shared::AuthUserInfo;
use super::tokens::{
    AuthenticatedClaims, decode_access_claims, forge_restriction, peer_ip, user_agent,
};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{auth_session_repo, user_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    AppConfigRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, SharedRuntimeState,
};
use crate::services::ops::audit;
use actix_web::HttpRequest;
use aster_yggdrasil_model::entities::{auth_session, user};
use chrono::Utc;
use sea_orm::{ActiveValue::Set, ConnectionTrait};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
/// Session state carried by a token pair: normal authentication or a
/// restricted session that may only change the password.
pub enum AuthTokenStatus {
    /// Full access session.
    Authenticated,
    /// Restricted session issued when `must_change_password` is set; only
    /// password-change routes accept it.
    PasswordChangeRequired,
    /// Restricted session whose user must review the account's other ways in
    /// (after a recovery) before anything else.
    AccessReviewRequired,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Client-safe subset of a token bundle; tokens themselves travel in cookies.
pub struct AuthTokenResponse {
    /// Access token lifetime in seconds.
    pub expires_in: u64,
    /// Whether this is a full session or restricted to password change.
    pub status: AuthTokenStatus,
}

#[derive(Debug, Clone)]
/// A freshly issued access/refresh token pair plus the session metadata the
/// route layer needs to respond and audit.
pub struct AuthTokenBundle {
    /// Signed JWT access token.
    pub access_token: String,
    /// Signed JWT refresh token; its jti is tracked on the session row.
    pub refresh_token: String,
    /// Access token lifetime in seconds.
    pub expires_in: u64,
    /// Whether this is a full session or restricted to password change.
    pub status: AuthTokenStatus,
    /// Authenticated user snapshot returned alongside the tokens.
    pub user: AuthUserInfo,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// One user session as shown in the account "active sessions" list.
pub struct AuthSessionInfo {
    /// Session id (UUID) used when revoking this session.
    pub id: String,
    /// Whether this session matches the refresh token the request presented.
    pub is_current: bool,
    /// Client user agent captured at session creation/refresh.
    pub user_agent: Option<String>,
    /// Peer IP captured at session creation/refresh.
    pub ip_address: Option<String>,
    /// When the session was created.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// Last time this session refreshed its tokens or was seen.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub last_seen_at: chrono::DateTime<chrono::Utc>,
    /// When the session's current refresh token expires.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub refresh_expires_at: chrono::DateTime<chrono::Utc>,
    /// Whether the session has been revoked (explicitly or by revoking others).
    pub revoked: bool,
}

impl From<auth_session::Model> for AuthSessionInfo {
    fn from(value: auth_session::Model) -> Self {
        Self {
            id: value.id,
            is_current: false,
            user_agent: value.user_agent,
            ip_address: value.ip_address,
            created_at: value.created_at,
            last_seen_at: value.last_seen_at,
            refresh_expires_at: value.refresh_expires_at,
            revoked: value.revoked_at.is_some(),
        }
    }
}

impl AuthSessionInfo {
    fn from_model(value: auth_session::Model, current_refresh_jti: Option<&str>) -> Self {
        let is_current =
            current_refresh_jti.is_some_and(|refresh_jti| refresh_jti == value.current_refresh_jti);
        Self {
            id: value.id,
            is_current,
            user_agent: value.user_agent,
            ip_address: value.ip_address,
            created_at: value.created_at,
            last_seen_at: value.last_seen_at,
            refresh_expires_at: value.refresh_expires_at,
            revoked: value.revoked_at.is_some(),
        }
    }
}

impl AuthTokenBundle {
    /// Strips the token values and user, leaving the client-safe response.
    pub fn response(&self) -> AuthTokenResponse {
        AuthTokenResponse {
            expires_in: self.expires_in,
            status: self.status,
        }
    }
}

/// Revokes one of the user's sessions by id and writes a user audit entry.
/// Returns whether the revoked session was the one that presented
/// `current_refresh_token`, so the route layer can clear cookies.
pub async fn revoke_session<S>(
    state: &S,
    user_id: i64,
    session_id: &str,
    current_refresh_token: Option<&str>,
    req: &HttpRequest,
) -> Result<bool>
where
    S: SharedRuntimeState,
{
    tracing::debug!(user_id, session_id, "revoking auth session");
    let current_refresh_jti = optional_refresh_jti_from_token(state, current_refresh_token);
    let revoked_current =
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            let session = auth_session_repo::find_by_id_for_user(txn, user_id, session_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        AsterErrorCode::AuthSessionNotFound,
                        format!("auth session '{session_id}'"),
                    )
                })?;
            let revoked_current = current_refresh_jti
                .as_deref()
                .is_some_and(|refresh_jti| refresh_jti == session.current_refresh_jti);
            auth_session_repo::revoke_by_id_for_user(txn, user_id, session_id, Utc::now())
                .await
                .map(|_| revoked_current)
        })
        .await?;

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

    tracing::debug!(
        user_id,
        session_id,
        revoked_current,
        "auth session revocation completed"
    );
    Ok(revoked_current)
}

/// Revokes every session of the user except the one that presented
/// `current_refresh_token` and writes a user audit entry. Returns the number
/// of sessions revoked. Fails when the current token has no live session.
pub async fn revoke_other_sessions<S>(
    state: &S,
    user_id: i64,
    current_refresh_token: &str,
    req: &HttpRequest,
) -> Result<u64>
where
    S: SharedRuntimeState,
{
    tracing::debug!(user_id, "revoking other auth sessions");
    let current_refresh_jti = refresh_jti_from_token(state, current_refresh_token)?;
    let removed = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        let current_session = auth_session_repo::find_by_refresh_jti(txn, &current_refresh_jti)
            .await?
            .ok_or_else(|| AsterError::auth_token_invalid("missing current session"))?;
        if current_session.user_id != user_id {
            return Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthSessionRevocationFailed,
                "current session does not belong to user",
            ));
        }
        if current_session.revoked_at.is_some() {
            return Err(AsterError::auth_token_invalid("missing current session"));
        }
        auth_session_repo::revoke_all_for_user_except_id(
            txn,
            user_id,
            &current_session.id,
            Utc::now(),
        )
        .await
    })
    .await?;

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

/// Lists all of the user's sessions (revoked ones included), flagging which
/// one matches `current_refresh_token`.
pub async fn list_sessions<S>(
    state: &S,
    user_id: i64,
    current_refresh_token: Option<&str>,
) -> Result<Vec<AuthSessionInfo>>
where
    S: SharedRuntimeState,
{
    let current_refresh_jti = optional_refresh_jti_from_token(state, current_refresh_token);
    let sessions = auth_session_repo::list_by_user(state.reader_db(), user_id).await?;
    tracing::debug!(
        user_id,
        count = sessions.len(),
        has_current_refresh_token = current_refresh_jti.is_some(),
        "listed auth sessions"
    );
    Ok(sessions
        .into_iter()
        .map(|session| AuthSessionInfo::from_model(session, current_refresh_jti.as_deref()))
        .collect())
}

/// Cursor-paginated variant of [`list_sessions`], ordered by
/// `(last_seen_at, id)`; `limit` is clamped to 1..=100.
pub async fn list_sessions_cursor<S>(
    state: &S,
    user_id: i64,
    current_refresh_token: Option<&str>,
    limit: u64,
    cursor: Option<(chrono::DateTime<chrono::Utc>, String)>,
) -> Result<aster_forge_api::CursorPage<AuthSessionInfo, aster_forge_api::DateTimeStringCursor>>
where
    S: SharedRuntimeState,
{
    let current_refresh_jti = optional_refresh_jti_from_token(state, current_refresh_token);
    let limit = limit.clamp(1, 100);
    let page =
        auth_session_repo::list_by_user_cursor(state.reader_db(), user_id, limit, cursor).await?;
    let next_cursor = if page.has_more {
        page.items
            .last()
            .map(|session| aster_forge_api::DateTimeStringCursor {
                value: session.last_seen_at,
                id: session.id.clone(),
            })
    } else {
        None
    };
    let items = page
        .items
        .into_iter()
        .map(|session| AuthSessionInfo::from_model(session, current_refresh_jti.as_deref()))
        .collect::<Vec<_>>();
    tracing::debug!(
        user_id,
        returned = items.len(),
        total = page.total,
        limit,
        has_current_refresh_token = current_refresh_jti.is_some(),
        "listed auth sessions page"
    );
    Ok(aster_forge_api::CursorPage::new(
        items,
        page.total,
        limit,
        next_cursor,
    ))
}

/// Deletes sessions whose refresh tokens have expired. Returns the number of
/// rows removed; intended for the cleanup task.
pub async fn cleanup_expired_auth_sessions<S: DatabaseRuntimeState>(state: &S) -> Result<u64> {
    auth_session_repo::delete_expired(state.writer_db(), Utc::now()).await
}
