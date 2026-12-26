//! Login session routes: password login, refresh, logout, current user,
//! password change, and the signed-in user's session list.

use super::{authenticated_response, cookie_headers, ensure_trusted_source, with_cookies};
use crate::api::dto::{
    ChangePasswordReq, LoginReq, LogoutResp, RemovedCountResponse, validate_request,
};
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::{AccountRuntimeState as _, AppState};
use crate::services::{auth::captcha, auth::local};
use actix_web::http::header::{HeaderName, HeaderValue};
use actix_web::{HttpRequest, HttpResponse, ResponseError as _, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeStringCursor};
use aster_forge_api::{LimitQuery, parse_datetime_string_cursor};
use aster_forge_auth::browser::RequestSourceMode;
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
        (status = 403, description = "The request names another site as its source"),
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
    // The browser transport checks a cookie request's source and CSRF token here; the source
    // check's proof is what setting the new session's cookies takes.
    let user = local::current_session(state.get_ref(), &req).await?;
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    let proof = aster_forge_auth::sessions::PasswordChangeProof::new(user.live())
        .map_err(|error| AsterError::auth_token_invalid(format!("session proof: {error}")))?;
    let source = local::RequestClient::of(&req)?.address();
    let session = local::change_password(
        state.get_ref(),
        checked,
        &proof,
        body.current_password.as_deref(),
        &body.new_password,
        source,
        &req,
    )
    .await?;
    authenticated_response(state.get_ref(), &req, &session)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/access-review/finish",
    tag = "auth",
    operation_id = "finish_access_review",
    responses(
        (status = 200, description = "Review finished; this session goes on with fresh cookies and every other session ended", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 401, description = "The session ended; sign in again"),
        (status = 403, description = "The request names another site as its source"),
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
    // The browser transport checks a cookie request's source and CSRF token here; the source
    // check's proof is what setting the new session's cookies takes.
    let user = local::current_session(state.get_ref(), &req).await?;
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    let proof = aster_forge_auth::sessions::AccessReviewProof::new(user.live())
        .map_err(|error| AsterError::auth_token_invalid(format!("session proof: {error}")))?;
    let session = local::finish_access_review(state.get_ref(), checked, &proof, &req).await?;
    authenticated_response(state.get_ref(), &req, &session)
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
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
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
    let session = match local::sign_in_with_password(
        state.get_ref(),
        &body.identifier,
        &body.password,
        checked,
        &req,
    )
    .await?
    {
        local::PasswordSignIn::SignedIn(session) => session,
        local::PasswordSignIn::Backoff {
            retry_after_seconds,
        } => {
            tracing::warn!(
                retry_after_seconds,
                "auth login rejected by login failure backoff"
            );
            return Ok(
                crate::api::middleware::rate_limit::too_many_requests_response(retry_after_seconds),
            );
        }
    };
    tracing::debug!(
        user_id = session.account().get(),
        "auth login request completed"
    );
    authenticated_response(state.get_ref(), &req, &session)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/refresh",
    tag = "auth",
    operation_id = "refresh_token",
    responses(
        (status = 200, description = "Fresh session cookies issued", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 401, description = "Refresh token is missing, invalid, expired, or stale; the session cookies are cleared"),
        (status = 403, description = "CSRF token missing or invalid, or an untrusted request source"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
)]
/// Exchanges the refresh cookie for a fresh session and re-issues the session
/// cookies; a refused refresh clears them.
pub async fn refresh(state: web::Data<AppState>, req: HttpRequest) -> Result<HttpResponse> {
    tracing::debug!("auth refresh request received");
    match local::refresh(state.get_ref(), &req).await? {
        local::PanelRefresh::Rotated(session) => {
            tracing::debug!(
                user_id = session.account().get(),
                "auth refresh request completed"
            );
            authenticated_response(state.get_ref(), &req, &session)
        }
        local::PanelRefresh::Refused(cleared) => {
            // The error's own answer (status, Content-Type, body), with the clearing cookies.
            let mut resp =
                AsterError::auth_token_invalid("refresh token is no longer valid").error_response();
            for (name, value) in cookie_headers(state.get_ref(), &req, &cleared)? {
                let header = HeaderName::try_from(name)
                    .ok()
                    .zip(HeaderValue::try_from(value).ok())
                    .ok_or_else(|| AsterError::internal_error("a cookie header is not valid"))?;
                resp.headers_mut().append(header.0, header.1);
            }
            Ok(resp)
        }
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/logout",
    tag = "auth",
    operation_id = "logout",
    responses(
        (status = 200, description = "Session sign-out result and auth cookies cleared", body = inline(ApiResponse<LogoutResp>)),
        (status = 403, description = "CSRF token missing or invalid, or an untrusted request source"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
)]
/// Signs out the session the session cookies name (by the refresh cookie once
/// the access token expired), whatever its restriction, and clears the cookies.
pub async fn logout(state: web::Data<AppState>, req: HttpRequest) -> Result<HttpResponse> {
    tracing::debug!("auth logout request received");
    let signed_out = local::sign_out(state.get_ref(), &req).await?;
    tracing::debug!(
        revoked = signed_out.revoked,
        "auth logout request completed"
    );
    Ok(with_cookies(
        state.get_ref(),
        &req,
        HttpResponse::Ok(),
        &signed_out.cookies,
    )?
    .json(ApiResponse::ok(LogoutResp {
        revoked: signed_out.revoked,
    })))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/me",
    tag = "auth",
    operation_id = "get_current_user",
    responses(
        (status = 200, description = "Current authenticated user, with the session's recent window and the server's time", body = inline(ApiResponse<local::CurrentUserInfo>)),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "User is disabled"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Returns the authenticated user's account info, resolving the caller from
/// the access cookie or bearer token; a restricted session gets it too.
pub async fn me(state: web::Data<AppState>, req: HttpRequest) -> Result<HttpResponse> {
    tracing::debug!("auth me request received");
    let signed_in = local::current_session(state.get_ref(), &req).await?;
    let info = local::current_user_info(state.get_ref(), &signed_in).await?;
    tracing::debug!(user_id = info.user.id, "auth me request completed");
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
    tracing::debug!(
        user_id,
        limit = limit.get(),
        "auth sessions list request received"
    );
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
        (status = 200, description = "Other login devices and every launcher session revoked", body = inline(ApiResponse<RemovedCountResponse>)),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "User is disabled"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Revokes every panel session of the current user except the request's own, and every
/// launcher session, returning the number of sessions removed.
pub async fn delete_other_sessions(
    state: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse> {
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    let user_id = signed_in.user().id();
    tracing::debug!(user_id, "auth revoke other sessions request received");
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
    let revoked_current =
        local::revoke_session(state.get_ref(), &signed_in, session_id.as_str(), &req).await?;

    let cleared = if revoked_current {
        state.accounts().browser(state.runtime_config()).cleared()
    } else {
        Vec::new()
    };
    let mut response = with_cookies(state.get_ref(), &req, HttpResponse::Ok(), &cleared)?;
    tracing::debug!(
        user_id,
        session_id,
        revoked_current,
        "auth revoke session request completed"
    );
    Ok(response.json(ApiResponse::<()>::ok_empty()))
}
