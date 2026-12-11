//! Login session routes: password login, refresh, logout, current user,
//! password change, and the signed-in user's session list.

use super::cookies::{
    REFRESH_COOKIE, clear_access_cookie, clear_csrf_cookie, clear_refresh_cookie,
};
use super::{authenticated_response, ensure_cookie_write_allowed};
use crate::api::dto::{
    ChangePasswordReq, LoginReq, LogoutResp, RefreshReq, RemovedCountResponse, validate_request,
};
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::auth::request::access_cookie_token;
use crate::services::{auth::captcha, auth::local};
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeStringCursor};
use aster_forge_api::{LimitQuery, parse_datetime_string_cursor};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use validator::Validate;

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Cursor query for paginating the current user's auth sessions.
pub struct AuthSessionCursorQuery {
    /// Resume listing after sessions last seen at or before this timestamp.
    pub after_last_seen_at: Option<DateTime<Utc>>,
    /// Tiebreaker session ID for entries sharing the same `last_seen_at`.
    pub after_id: Option<String>,
}

fn refresh_token_from_request(
    req: &HttpRequest,
    body: Option<&web::Json<RefreshReq>>,
) -> Result<String> {
    req.cookie_0_18(REFRESH_COOKIE)
        .map(|cookie| cookie.value().to_string())
        .or_else(|| body.map(|body| body.refresh_token.clone()))
        .filter(|token| !token.trim().is_empty())
        .ok_or_else(|| AsterError::auth_token_invalid("missing refresh token"))
}

#[aster_forge_api_docs_macros::path(
    put,
    path = "/api/v1/auth/password",
    tag = "auth",
    operation_id = "change_password",
    request_body = ChangePasswordReq,
    responses(
        (status = 200, description = "Password updated and fresh session cookies issued", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 400, description = "Invalid new password"),
        (status = 401, description = "Current password is invalid"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Changes the current user's password after verifying the existing one: this session goes on
/// with new auth cookies, every other session ends.
pub async fn change_password(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<ChangePasswordReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let user = local::current_session(state.get_ref(), &req).await?;
    let proof = aster_forge_auth::sessions::PasswordChangeProof::new(user.live())
        .map_err(|error| AsterError::auth_token_invalid(format!("session proof: {error}")))?;
    let source = local::RequestClient::of(state.get_ref(), &req).backoff_source()?;
    let session = local::change_password(
        state.get_ref(),
        &proof,
        &body.current_password,
        &body.new_password,
        source,
        &req,
    )
    .await?;
    authenticated_response(state.get_ref(), session)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/access-review/finish",
    tag = "auth",
    operation_id = "finish_access_review",
    responses(
        (status = 200, description = "Review finished; this session goes on with fresh cookies and every other session ended", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 401, description = "The session ended; sign in again"),
        (status = 409, description = "`auth.access_review_not_due`: no access review is due; the session and its cookies stay as they are"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Finishes the access review a password reset opened: every other session of the account and
/// its pending second-factor sign-ins end, and this session goes on with new auth cookies.
pub async fn finish_access_review(
    state: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse> {
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let user = local::current_session(state.get_ref(), &req).await?;
    let proof = aster_forge_auth::sessions::AccessReviewProof::new(user.live())
        .map_err(|error| AsterError::auth_token_invalid(format!("session proof: {error}")))?;
    let session = local::finish_access_review(state.get_ref(), &proof, &req).await?;
    authenticated_response(state.get_ref(), session)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/login",
    tag = "auth",
    operation_id = "login",
    request_body = LoginReq,
    responses(
        (status = 200, description = "Session cookies issued", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 401, description = "Invalid credentials"),
        (status = 403, description = "User is disabled"),
        (status = 429, description = "IP rate limit or login failure backoff"),
    ),
)]
/// Authenticates a user by username/email and password, issuing access and
/// refresh session cookies on success.
pub async fn login(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<LoginReq>,
) -> Result<HttpResponse> {
    tracing::debug!(
        identifier_len = body.identifier.len(),
        identifier_has_at = body.identifier.contains('@'),
        "auth login request received"
    );
    validate_request(&*body)?;
    captcha::verify_if_required(
        state.get_ref(),
        captcha::CaptchaRequirement::Login,
        body.captcha_challenge_id.as_deref(),
        body.captcha_answer.as_deref(),
    )
    .await?;
    // Order: IP limit (the `auth` tier wrapping this route in
    // `auth::configure`) -> captcha -> per-account failure backoff ->
    // credentials. A request over the IP limit never gets here, so it neither
    // counts toward nor extends the backoff. With the captcha first, an
    // enabled login captcha keeps unsolved requests from feeding or probing
    // an account's backoff, so holding a real user in backoff costs one
    // solved captcha per attempt.
    let data =
        match local::sign_in_with_password(state.get_ref(), &body.identifier, &body.password, &req)
            .await?
        {
            local::PasswordSignIn::SignedIn(data) => data,
            local::PasswordSignIn::Backoff {
                retry_after_seconds,
            } => {
                tracing::warn!(
                    retry_after_seconds,
                    "auth login rejected by login failure backoff"
                );
                return Ok(
                    crate::api::middleware::rate_limit::too_many_requests_response(
                        retry_after_seconds,
                    ),
                );
            }
        };
    tracing::debug!(user_id = data.user.id, "auth login request completed");
    authenticated_response(state.get_ref(), data)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/refresh",
    tag = "auth",
    operation_id = "refresh_token",
    responses(
        (status = 200, description = "Fresh session cookies issued", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 401, description = "Refresh token is invalid, expired, or stale"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
)]
/// Exchanges a valid refresh token (from cookie or body) for a fresh session
/// and re-issues the auth cookies.
pub async fn refresh(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: Option<web::Json<RefreshReq>>,
) -> Result<HttpResponse> {
    tracing::debug!(
        has_json_body = body.is_some(),
        has_refresh_cookie = req.cookie_0_18(REFRESH_COOKIE).is_some(),
        "auth refresh request received"
    );
    if let Some(body) = body.as_ref() {
        validate_request(&**body)?;
    }
    if req.cookie_0_18(REFRESH_COOKIE).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let refresh_token = refresh_token_from_request(&req, body.as_ref())?;
    let data = local::refresh(state.get_ref(), &refresh_token, &req).await?;
    tracing::debug!(user_id = data.user.id, "auth refresh request completed");
    authenticated_response(state.get_ref(), data)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/logout",
    tag = "auth",
    operation_id = "logout",
    responses(
        (status = 200, description = "Session sign-out result and auth cookies cleared", body = inline(ApiResponse<LogoutResp>)),
        (status = 429, description = "Per-IP api rate limit"),
    ),
)]
/// Signs out the session of the presented access token, whatever its
/// restriction, and clears the auth cookies regardless of the outcome.
pub async fn logout(state: web::Data<AppState>, req: HttpRequest) -> Result<HttpResponse> {
    tracing::debug!(
        has_access_cookie = access_cookie_token(&req).is_some(),
        has_refresh_cookie = req.cookie_0_18(REFRESH_COOKIE).is_some(),
        "auth logout request received"
    );
    if access_cookie_token(&req).is_some() || req.cookie_0_18(REFRESH_COOKIE).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }

    let revoked = if let Some(access_token) = crate::services::auth::request::access_token(&req) {
        local::sign_out(state.get_ref(), &access_token, &req).await?
    } else {
        false
    };
    let secure = state.get_ref().runtime_config().auth().cookie_secure;
    tracing::debug!(revoked, "auth logout request completed");
    Ok(HttpResponse::Ok()
        .cookie_0_18(clear_access_cookie(secure))
        .cookie_0_18(clear_refresh_cookie(secure))
        .cookie_0_18(clear_csrf_cookie(secure))
        .json(ApiResponse::ok(LogoutResp { revoked })))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/me",
    tag = "auth",
    operation_id = "get_current_user",
    responses(
        (status = 200, description = "Current authenticated user", body = inline(ApiResponse<local::AuthUserInfo>)),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "User is disabled"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Returns the authenticated user's account info, resolving the caller from
/// the access cookie or bearer token; a restricted session gets it too.
pub async fn me(state: web::Data<AppState>, req: HttpRequest) -> Result<HttpResponse> {
    tracing::debug!(
        has_access_cookie = access_cookie_token(&req).is_some(),
        has_authorization_header = req.headers().get(header::AUTHORIZATION).is_some(),
        "auth me request received"
    );
    let signed_in = local::current_session(state.get_ref(), &req).await?;
    let info = local::auth_user_info(state.get_ref(), signed_in.user()).await?;
    tracing::debug!(user_id = info.id, "auth me request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(info)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/sessions",
    tag = "auth",
    operation_id = "list_auth_sessions",
    params(LimitQuery, AuthSessionCursorQuery),
    responses(
        (status = 200, description = "Current user's sessions", body = inline(ApiResponse<CursorPage<local::AuthSessionInfo, DateTimeStringCursor>>)),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "User is disabled"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists the current user's live login sessions with cursor pagination,
/// flagging the request's own session.
pub async fn sessions(
    state: web::Data<AppState>,
    req: HttpRequest,
    page: web::Query<LimitQuery>,
    cursor_query: web::Query<AuthSessionCursorQuery>,
) -> Result<HttpResponse> {
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    let user_id = signed_in.user().id();
    let limit = page.limit_or(50, 100);
    let cursor = parse_datetime_string_cursor(
        cursor_query.after_last_seen_at,
        cursor_query.after_id.clone(),
        "auth session",
    )?;
    tracing::debug!(user_id, limit, "auth sessions list request received");
    let sessions = local::list_sessions_cursor(state.get_ref(), &signed_in, limit, cursor).await?;
    tracing::debug!(
        user_id,
        returned = sessions.items.len(),
        total = sessions.total,
        "auth sessions list request completed"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(sessions)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/auth/sessions/others",
    tag = "auth",
    operation_id = "revoke_other_auth_sessions",
    responses(
        (status = 200, description = "Other login devices revoked", body = inline(ApiResponse<RemovedCountResponse>)),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "User is disabled"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Revokes every panel session of the current user except the request's own,
/// returning the number of sessions removed.
pub async fn delete_other_sessions(
    state: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse> {
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    let user_id = signed_in.user().id();
    tracing::debug!(user_id, "auth revoke other sessions request received");
    ensure_cookie_write_allowed(state.get_ref(), &req)?;
    let removed = local::revoke_other_sessions(state.get_ref(), &signed_in, &req).await?;
    tracing::debug!(
        user_id,
        removed,
        "auth revoke other sessions request completed"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(RemovedCountResponse { removed })))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/auth/sessions/{id}",
    tag = "auth",
    operation_id = "revoke_auth_session",
    params(("id" = String, Path, description = "Session ID")),
    responses(
        (status = 200, description = "Login device revoked"),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "User is disabled"),
        (status = 404, description = "Session not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Revokes one of the current user's sessions by ID; when it is the caller's
/// own session the auth cookies are cleared in the response.
pub async fn delete_session(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    let user_id = signed_in.user().id();
    let session_id = path.into_inner();
    tracing::debug!(user_id, session_id, "auth revoke session request received");
    ensure_cookie_write_allowed(state.get_ref(), &req)?;
    let revoked_current =
        local::revoke_session(state.get_ref(), &signed_in, session_id.as_str(), &req).await?;

    let secure = state.get_ref().runtime_config().auth().cookie_secure;
    let mut response = HttpResponse::Ok();
    if revoked_current {
        response
            .cookie_0_18(clear_access_cookie(secure))
            .cookie_0_18(clear_refresh_cookie(secure))
            .cookie_0_18(clear_csrf_cookie(secure));
    }
    tracing::debug!(
        user_id,
        session_id,
        revoked_current,
        "auth revoke session request completed"
    );
    Ok(response.json(ApiResponse::<()>::ok_empty()))
}
