//! Administrator user capability ban routes.

use actix_web::{HttpRequest, HttpResponse, web};

use crate::api::dto::{
    AdminUserBanListQuery, CreateUserBanReq, RevokeUserBanReq, UpdateUserBanReq, validate_request,
};
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::{auth::local, ops::audit, user};
use aster_forge_api::{LimitQuery, parse_datetime_id_cursor};
use aster_forge_auth::sessions::Actor;

#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor};

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/user-bans",
    tag = "admin",
    operation_id = "admin_list_user_bans",
    params(LimitQuery, AdminUserBanListQuery),
    responses(
        (status = 200, description = "User capability bans", body = inline(ApiResponse<CursorPage<user::ban::UserBanInfo, DateTimeIdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists user capability bans with optional user, scope, and status filters,
/// including an effective-only view of bans currently in force.
pub async fn list_user_bans(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<AdminUserBanListQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let cursor = parse_datetime_id_cursor(query.after_created_at, query.after_id, "user ban")?;
    let bans = user::ban::list_user_bans(
        state.get_ref(),
        user::ban::ListUserBansInput {
            limit: page.limit_or(50, 100),
            cursor,
            user_id: query.user_id,
            scope: query.scope.clone(),
            status: query.status,
            effective_only: query.effective_only,
        },
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(bans)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/user-bans/{ban_id}",
    tag = "admin",
    operation_id = "admin_get_user_ban",
    params(("ban_id" = i64, Path, description = "User ban ID")),
    responses(
        (status = 200, description = "User capability ban detail", body = inline(ApiResponse<user::ban::UserBanInfo>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User ban not found"),
    ),
    security(("bearer" = [])),
)]
/// Returns a single user capability ban by ID, including its scope, status,
/// and effective status.
pub async fn get_user_ban(
    state: web::Data<AppState>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let ban = user::ban::get_user_ban(state.get_ref(), path.into_inner()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ban)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/users/{user_id}/bans",
    tag = "admin",
    operation_id = "admin_create_user_ban",
    request_body = CreateUserBanReq,
    params(("user_id" = i64, Path, description = "Target user ID")),
    responses(
        (status = 200, description = "Created user capability ban", body = inline(ApiResponse<user::ban::UserBanInfo>)),
        (status = 400, description = "Invalid user ban request"),
        (status = 401, description = "Unauthorized, or sign in again"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Target user not found"),
    ),
    security(("bearer" = [])),
)]
/// Creates a capability ban for a user (optionally time-bounded), records an
/// audit entry, and takes effect on the banned scopes.
pub async fn create_user_ban(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<CreateUserBanReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    // Forge judges the administrator's session again under the account locks.
    let proof = signed_in.proof()?;
    let actor = signed_in.into_user();
    let ban = user::ban::create_user_ban(
        state.get_ref(),
        Actor::Session(&proof),
        user::ban::CreateUserBanInput {
            target_user_id: path.into_inner(),
            scopes: body.scopes.clone(),
            reason: body.reason.clone(),
            public_reason: body.public_reason.clone(),
            admin_note: body.admin_note.clone(),
            starts_at: body.starts_at,
            expires_at: body.expires_at,
        },
    )
    .await?;
    log_user_ban_audit(
        state.get_ref(),
        &req,
        actor.id(),
        audit::AuditAction::AdminCreateUserBan,
        &ban,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ban)))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/admin/user-bans/{ban_id}",
    tag = "admin",
    operation_id = "admin_update_user_ban",
    request_body = UpdateUserBanReq,
    params(("ban_id" = i64, Path, description = "User ban ID")),
    responses(
        (status = 200, description = "Updated user capability ban", body = inline(ApiResponse<user::ban::UserBanInfo>)),
        (status = 400, description = "Invalid user ban request"),
        (status = 401, description = "Unauthorized, or sign in again"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User ban not found"),
    ),
    security(("bearer" = [])),
)]
/// Updates a user capability ban's scopes, reasons, or schedule, and records
/// the change in the audit log.
pub async fn update_user_ban(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<UpdateUserBanReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    // Forge judges the administrator's session again under the account locks.
    let proof = signed_in.proof()?;
    let actor = signed_in.into_user();
    let ban = user::ban::update_user_ban(
        state.get_ref(),
        Actor::Session(&proof),
        path.into_inner(),
        user::ban::UpdateUserBanInput {
            scopes: body.scopes.clone(),
            reason: body.reason.clone(),
            public_reason: body.public_reason.clone(),
            admin_note: body.admin_note.clone(),
            starts_at: body.starts_at,
            expires_at: body.expires_at,
        },
    )
    .await?;
    log_user_ban_audit(
        state.get_ref(),
        &req,
        actor.id(),
        audit::AuditAction::AdminUpdateUserBan,
        &ban,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ban)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/user-bans/{ban_id}/revoke",
    tag = "admin",
    operation_id = "admin_revoke_user_ban",
    request_body = RevokeUserBanReq,
    params(("ban_id" = i64, Path, description = "User ban ID")),
    responses(
        (status = 200, description = "Revoked user capability ban", body = inline(ApiResponse<user::ban::UserBanInfo>)),
        (status = 400, description = "Invalid user ban state"),
        (status = 401, description = "Unauthorized, or sign in again"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User ban not found"),
    ),
    security(("bearer" = [])),
)]
/// Lifts a user capability ban early (before its natural expiry) with a
/// revoke note, recording the revocation in the audit log.
pub async fn revoke_user_ban(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<RevokeUserBanReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    // Forge judges the administrator's session again under the account locks.
    let proof = signed_in.proof()?;
    let actor = signed_in.into_user();
    let ban = user::ban::revoke_user_ban(
        state.get_ref(),
        Actor::Session(&proof),
        path.into_inner(),
        body.revoke_note.clone(),
    )
    .await?;
    log_user_ban_audit(
        state.get_ref(),
        &req,
        actor.id(),
        audit::AuditAction::AdminRevokeUserBan,
        &ban,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ban)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/user-bans/{ban_id}/events",
    tag = "admin",
    operation_id = "admin_list_user_ban_events",
    params(("ban_id" = i64, Path, description = "User ban ID")),
    responses(
        (status = 200, description = "User ban events", body = inline(ApiResponse<Vec<user::ban::UserBanEventInfo>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User ban not found"),
    ),
    security(("bearer" = [])),
)]
/// Returns the event history of a user capability ban (creation, updates,
/// and revocation) in chronological order.
pub async fn list_user_ban_events(
    state: web::Data<AppState>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let events = user::ban::list_user_ban_events(state.get_ref(), path.into_inner()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(events)))
}

async fn log_user_ban_audit(
    state: &AppState,
    req: &HttpRequest,
    actor_user_id: i64,
    action: audit::AuditAction,
    ban: &user::ban::UserBanInfo,
) {
    let ctx = audit::AuditContext::from_request(req, actor_user_id);
    audit::log_with_details(
        state,
        &ctx,
        action,
        audit::AuditEntityType::UserBan,
        Some(ban.id),
        Some(&ban_scope_entity_name(&ban.scopes)),
        || {
            audit::details(audit::UserBanAuditDetails {
                target_user_id: ban.user_id,
                scopes: &ban.scopes,
                status: ban.status,
                effective_status: ban.effective_status,
                reason: &ban.reason,
                public_reason: ban.public_reason.as_deref(),
                admin_note: ban.admin_note.as_deref(),
                revoke_note: ban.revoke_note.as_deref(),
                starts_at: ban.starts_at,
                expires_at: ban.expires_at,
            })
        },
    )
    .await;
}

fn ban_scope_entity_name(
    scopes: &[aster_yggdrasil_model::types::permission::PermissionId],
) -> String {
    scopes
        .iter()
        .map(|scope| scope.as_str())
        .collect::<Vec<_>>()
        .join(",")
}
