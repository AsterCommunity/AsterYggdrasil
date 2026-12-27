//! Administrator user-group API routes.

use actix_web::{HttpMessage, HttpRequest, HttpResponse, web};

use crate::api::dto::{CreateUserGroupReq, UpdateUserGroupReq, validate_request};
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::auth::local::AuthUserInfo;
use crate::services::ops::audit;
use crate::services::user::group::{self, UserGroupInfo};

fn current_admin_user_id(req: &HttpRequest) -> Result<i64> {
    req.extensions()
        .get::<AuthUserInfo>()
        .map(|user| user.id)
        .ok_or_else(|| AsterError::internal_error("missing authenticated user in request context"))
}

fn group_audit_details(group: &UserGroupInfo) -> Option<serde_json::Value> {
    audit::details(serde_json::json!({
        "max_profiles": group.max_profiles,
        "max_textures": group.max_textures,
        "is_default": group.is_default,
        "member_count": group.member_count,
    }))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/user-groups",
    tag = "admin",
    operation_id = "admin_list_user_groups",
    responses(
        (status = 200, description = "User groups", body = inline(ApiResponse<Vec<UserGroupInfo>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists every user group with its limits and member count; the default group comes first.
pub async fn list_user_groups(state: web::Data<AppState>) -> Result<HttpResponse> {
    let groups = group::list_groups(state.get_ref()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(groups)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/user-groups/{id}",
    tag = "admin",
    operation_id = "admin_get_user_group",
    params(("id" = i64, Path, description = "User group ID")),
    responses(
        (status = 200, description = "User group", body = inline(ApiResponse<UserGroupInfo>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User group not found"),
    ),
    security(("bearer" = [])),
)]
/// Returns one user group by ID.
pub async fn get_user_group(
    state: web::Data<AppState>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let group = group::get_group(state.get_ref(), *path).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(group)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/user-groups",
    tag = "admin",
    operation_id = "admin_create_user_group",
    request_body = CreateUserGroupReq,
    responses(
        (status = 201, description = "User group created", body = inline(ApiResponse<UserGroupInfo>)),
        (status = 400, description = "Invalid user group or name already taken"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Creates a user group with profile and texture quotas and records it in the audit log.
pub async fn create_user_group(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<CreateUserGroupReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let group = group::create_group(
        state.get_ref(),
        group::CreateUserGroupInput {
            name: body.name.clone(),
            max_profiles: body.max_profiles,
            max_textures: body.max_textures,
        },
    )
    .await?;
    let ctx = audit::AuditContext::from_request(&req, current_admin_user_id(&req)?);
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::AdminCreateUserGroup,
        audit::AuditEntityType::UserGroup,
        Some(group.id),
        Some(&group.name),
        || group_audit_details(&group),
    )
    .await;
    Ok(HttpResponse::Created().json(ApiResponse::ok(group)))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/admin/user-groups/{id}",
    tag = "admin",
    operation_id = "admin_update_user_group",
    params(("id" = i64, Path, description = "User group ID")),
    request_body = UpdateUserGroupReq,
    responses(
        (status = 200, description = "User group updated", body = inline(ApiResponse<UserGroupInfo>)),
        (status = 400, description = "Invalid user group or name already taken"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User group not found"),
    ),
    security(("bearer" = [])),
)]
/// Updates a user group's name and quotas and records the change in the audit log.
pub async fn update_user_group(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<UpdateUserGroupReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let group = group::update_group(
        state.get_ref(),
        *path,
        group::UpdateUserGroupInput {
            name: body.name.clone(),
            max_profiles: body.max_profiles,
            max_textures: body.max_textures,
        },
    )
    .await?;
    let ctx = audit::AuditContext::from_request(&req, current_admin_user_id(&req)?);
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::AdminUpdateUserGroup,
        audit::AuditEntityType::UserGroup,
        Some(group.id),
        Some(&group.name),
        || group_audit_details(&group),
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(group)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/admin/user-groups/{id}",
    tag = "admin",
    operation_id = "admin_delete_user_group",
    params(("id" = i64, Path, description = "User group ID")),
    responses(
        (status = 200, description = "User group deleted; its members returned to the default group", body = inline(ApiResponse<UserGroupInfo>)),
        (status = 400, description = "The default user group cannot be deleted"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User group not found"),
    ),
    security(("bearer" = [])),
)]
/// Deletes a non-default user group; its members fall back to the default group, and the
/// deletion is recorded in the audit log.
pub async fn delete_user_group(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let group = group::delete_group(state.get_ref(), *path).await?;
    let ctx = audit::AuditContext::from_request(&req, current_admin_user_id(&req)?);
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::AdminDeleteUserGroup,
        audit::AuditEntityType::UserGroup,
        Some(group.id),
        Some(&group.name),
        || group_audit_details(&group),
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(group)))
}
