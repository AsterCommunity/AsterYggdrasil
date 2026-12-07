//! Signed-in user profile routes: email change, display name, and avatar.

use super::ensure_cookie_write_allowed;
use crate::api::cache::{conditional_response, weak_etag_for_bytes};
use crate::api::dto::{
    ActionMessageResp, RequestEmailChangeReq, UpdateAvatarSourceReq, UpdateProfileReq,
    validate_request,
};
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::auth::request::access_cookie_token;
use crate::services::{auth::local, ops::audit, user};
use actix_multipart::Multipart;
use actix_web::{HttpRequest, HttpResponse, web};

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/email/change",
    tag = "auth",
    operation_id = "request_email_change",
    request_body = RequestEmailChangeReq,
    responses(
        (status = 200, description = "Email change requested", body = inline(ApiResponse<local::AuthUserInfo>)),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Missing or invalid access token"),
        (status = 403, description = "Account pending activation"),
        (status = 429, description = "Per-IP auth rate limit or email change cooldown (with Retry-After)"),
    ),
    security(("bearer" = [])),
)]
/// Starts an email change for the current user. The answer is the same
/// whether or not the address is registered: a free address gets a
/// confirmation link, an address another account owns gets a notice.
pub async fn request_email_change(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<RequestEmailChangeReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let user = local::current_user(state.get_ref(), &req).await?;
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let info = match local::request_email_change(state.get_ref(), user.id, &body.new_email).await? {
        local::EmailChangeOutcome::Requested(info) => info,
        local::EmailChangeOutcome::CoolingDown {
            retry_after_seconds,
        } => {
            return Ok(
                crate::api::middleware::rate_limit::too_many_requests_response(retry_after_seconds),
            );
        }
    };
    let audit_ctx = audit::AuditContext::from_request(&req, user.id);
    audit::log(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserRequestEmailChange,
        audit::AuditEntityType::User,
        Some(user.id),
        Some(&user.username),
        None,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(info)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/email/change/resend",
    tag = "auth",
    operation_id = "resend_email_change",
    responses(
        (status = 200, description = "Email change confirmation resend request accepted", body = inline(ApiResponse<ActionMessageResp>)),
        (status = 401, description = "Missing or invalid access token"),
        (status = 429, description = "Per-IP auth rate limit or email change cooldown (with Retry-After)"),
    ),
    security(("bearer" = [])),
)]
/// Re-sends the confirmation email for a pending email change; the response
/// does not reveal whether a change is actually pending.
pub async fn resend_email_change(
    state: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req).await?;
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let result = match local::resend_email_change(state.get_ref(), user.id).await? {
        Some(local::EmailChangeOutcome::CoolingDown {
            retry_after_seconds,
        }) => {
            return Ok(
                crate::api::middleware::rate_limit::too_many_requests_response(retry_after_seconds),
            );
        }
        Some(local::EmailChangeOutcome::Requested(info)) => Some(info),
        None => None,
    };
    if let Some(info) = result {
        let audit_ctx = audit::AuditContext::from_request(&req, info.id);
        audit::log(
            state.get_ref(),
            &audit_ctx,
            audit::AuditAction::UserResendEmailChange,
            audit::AuditEntityType::User,
            Some(info.id),
            Some(&info.username),
            None,
        )
        .await;
    }
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ActionMessageResp {
        message: "If an email change is pending, a confirmation email will be sent".to_string(),
    })))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/auth/profile",
    tag = "auth",
    operation_id = "update_profile",
    request_body = UpdateProfileReq,
    responses(
        (status = 200, description = "Profile updated", body = inline(ApiResponse<user::profile::UserProfileInfo>)),
        (status = 400, description = "Invalid profile input"),
        (status = 401, description = "Missing or invalid access token"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Updates the current user's profile fields, currently the display name.
pub async fn patch_profile(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<UpdateProfileReq>,
) -> Result<HttpResponse> {
    tracing::debug!(
        display_name_changed = body.display_name.is_some(),
        "auth profile patch request received"
    );
    validate_request(&*body)?;
    let user = local::current_user(state.get_ref(), &req).await?;
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let profile =
        user::profile::update_profile(state.get_ref(), user.id, body.display_name.clone()).await?;
    tracing::debug!(user_id = user.id, "auth profile patch request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(profile)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/profile/avatar/upload",
    tag = "auth",
    operation_id = "upload_avatar",
    request_body(content = String, content_type = "multipart/form-data", description = "Avatar image to upload"),
    responses(
        (status = 200, description = "Avatar uploaded", body = inline(ApiResponse<user::profile::UserProfileInfo>)),
        (status = 400, description = "Invalid image upload"),
        (status = 401, description = "Missing or invalid access token"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Replaces the current user's avatar with the image in a multipart upload.
pub async fn upload_avatar(
    state: web::Data<AppState>,
    req: HttpRequest,
    mut payload: Multipart,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req).await?;
    tracing::debug!(user_id = user.id, "auth avatar upload request received");
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let profile = user::profile::upload_avatar(state.get_ref(), user.id, &mut payload).await?;
    tracing::debug!(user_id = user.id, "auth avatar upload request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(profile)))
}

#[aster_forge_api_docs_macros::path(
    put,
    path = "/api/v1/auth/profile/avatar/source",
    tag = "auth",
    operation_id = "set_avatar_source",
    request_body = UpdateAvatarSourceReq,
    responses(
        (status = 200, description = "Avatar source updated", body = inline(ApiResponse<user::profile::UserProfileInfo>)),
        (status = 400, description = "Invalid avatar source"),
        (status = 401, description = "Missing or invalid access token"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Sets the current user's avatar source preference and returns the updated
/// profile.
pub async fn put_avatar_source(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<UpdateAvatarSourceReq>,
) -> Result<HttpResponse> {
    tracing::debug!(source = ?body.source, "auth avatar source request received");
    validate_request(&*body)?;
    let user = local::current_user(state.get_ref(), &req).await?;
    if access_cookie_token(&req).is_some() {
        ensure_cookie_write_allowed(state.get_ref(), &req)?;
    }
    let profile = user::profile::set_avatar_source(state.get_ref(), user.id, body.source).await?;
    tracing::debug!(user_id = user.id, source = ?body.source, "auth avatar source request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(profile)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/profile/avatar/{size}",
    tag = "auth",
    operation_id = "get_self_avatar",
    params(("size" = u32, Path, description = "Avatar size (512 or 1024)")),
    responses(
        (status = 200, description = "Avatar image (WebP)"),
        (status = 401, description = "Missing or invalid access token"),
        (status = 404, description = "Avatar not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Serves the current user's own avatar image at the requested size with
/// conditional-request caching headers.
pub async fn get_self_avatar(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<u32>,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req).await?;
    tracing::debug!(
        user_id = user.id,
        size = *path,
        "auth self avatar request received"
    );
    let bytes = user::profile::get_avatar_bytes(state.get_ref(), user.id, *path).await?;
    tracing::debug!(
        user_id = user.id,
        size = *path,
        bytes = bytes.len(),
        "auth self avatar request completed"
    );
    let etag = weak_etag_for_bytes(&bytes);
    Ok(conditional_response(
        &req,
        bytes.into(),
        &etag,
        user::profile::AVATAR_CONTENT_TYPE,
        user::profile::AVATAR_CACHE_CONTROL,
    ))
}
