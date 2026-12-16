//! Passkey (WebAuthn) routes: credential management for the signed-in user
//! and passwordless login.

use super::{authenticated_response, ensure_trusted_source};
use crate::api::dto::{
    PasskeyLoginFinishReq, PasskeyLoginStartReq, PasskeyRegisterFinishReq, PasskeyRegisterStartReq,
    PatchPasskeyReq,
};
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::{auth::local, auth::passkey, ops::audit};
use actix_web::{HttpRequest, HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_forge_api::{LimitQuery, parse_datetime_id_cursor};
use aster_forge_auth::browser::RequestSourceMode;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use validator::Validate;

#[derive(Debug, Clone, Copy, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Cursor query for paginating the current user's passkeys.
pub struct AuthCreatedAtCursorQuery {
    /// Resume listing after passkeys created at or before this timestamp.
    pub after_created_at: Option<DateTime<Utc>>,
    /// Tiebreaker passkey ID for entries sharing the same `after_created_at`.
    pub after_id: Option<i64>,
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/passkeys",
    tag = "auth",
    operation_id = "list_passkeys",
    params(LimitQuery, AuthCreatedAtCursorQuery),
    responses(
        (status = 200, description = "Registered passkeys for current user", body = inline(ApiResponse<CursorPage<passkey::PasskeyInfo, DateTimeIdCursor>>)),
        (status = 401, description = "Not authenticated"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists the current user's registered passkeys with cursor pagination.
pub async fn list_passkeys(
    state: web::Data<AppState>,
    req: HttpRequest,
    page: web::Query<LimitQuery>,
    cursor_query: web::Query<AuthCreatedAtCursorQuery>,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let limit = page.limit_or(20, 100);
    let cursor = parse_datetime_id_cursor(
        cursor_query.after_created_at,
        cursor_query.after_id,
        "passkey",
    )?;
    tracing::debug!(
        user_id = user.id(),
        limit = limit.get(),
        "auth passkey list request received"
    );
    let items = passkey::list_passkeys_cursor(state.get_ref(), user.id(), limit, cursor).await?;
    tracing::debug!(
        user_id = user.id(),
        returned = items.items.len(),
        total = items.total,
        "auth passkey list request completed"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(items)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/passkeys/register/start",
    tag = "auth",
    operation_id = "start_passkey_registration",
    request_body = PasskeyRegisterStartReq,
    responses(
        (status = 200, description = "Passkey registration challenge", body = inline(ApiResponse<passkey::PasskeyRegisterStartResp>)),
        (status = 401, description = "Not authenticated"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Begins passkey registration for the current user, returning a WebAuthn
/// creation challenge bound to a flow ID.
pub async fn start_passkey_registration(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasskeyRegisterStartReq>,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    tracing::debug!(
        user_id = user.id(),
        has_name = body.name.is_some(),
        "auth passkey registration start request received"
    );
    let resp = passkey::start_registration(state.get_ref(), &user, body.name.as_deref()).await?;
    tracing::debug!(user_id = user.id(), flow_id = %resp.flow_id, "auth passkey registration start request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(resp)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/passkeys/register/finish",
    tag = "auth",
    operation_id = "finish_passkey_registration",
    request_body = PasskeyRegisterFinishReq,
    responses(
        (status = 200, description = "Passkey registered", body = inline(ApiResponse<passkey::PasskeyInfo>)),
        (status = 400, description = "Invalid passkey registration"),
        (status = 401, description = "Not authenticated"),
        (status = 403, description = "`auth.recent_sign_in_required`: signed in too long ago, confirm it's you (`/auth/reverify`) and repeat"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Verifies the authenticator response for a registration flow, stores the new
/// passkey, and writes a registration audit record.
pub async fn finish_passkey_registration(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasskeyRegisterFinishReq>,
) -> Result<HttpResponse> {
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    let user_id = signed_in.user().id();
    tracing::debug!(user_id = user_id, flow_id = %body.flow_id, has_name = body.name.is_some(), "auth passkey registration finish request received");
    let passkey = passkey::finish_registration(
        state.get_ref(),
        &signed_in,
        &body.flow_id,
        body.credential.clone(),
        body.name.as_deref(),
    )
    .await?;
    let audit_ctx = audit::AuditContext::from_request(&req, user_id);
    let details = passkey_info_audit_details(&passkey);
    audit::log_with_details(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserPasskeyRegister,
        audit::AuditEntityType::Passkey,
        Some(passkey.id),
        Some(&passkey.name),
        || details.clone(),
    )
    .await;
    tracing::debug!(
        user_id = user_id,
        passkey_id = passkey.id,
        "auth passkey registration finish request completed"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(passkey)))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/auth/passkeys/{id}",
    tag = "auth",
    operation_id = "rename_passkey",
    params(("id" = i64, Path, description = "Passkey ID")),
    request_body = PatchPasskeyReq,
    responses(
        (status = 200, description = "Passkey renamed", body = inline(ApiResponse<passkey::PasskeyInfo>)),
        (status = 400, description = "Invalid passkey name"),
        (status = 401, description = "Not authenticated"),
        (status = 404, description = "Passkey not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Renames one of the current user's passkeys and audits the previous and new
/// names.
pub async fn rename_passkey(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<PatchPasskeyReq>,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let id = path.into_inner();
    tracing::debug!(
        user_id = user.id(),
        passkey_id = id,
        "auth passkey rename request received"
    );
    let previous = passkey::find_for_user(state.get_ref(), id, user.id()).await?;
    let passkey = passkey::rename_passkey(state.get_ref(), user.id(), id, &body.name).await?;
    let audit_ctx = audit::AuditContext::from_request(&req, user.id());
    audit::log_with_details(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserPasskeyRename,
        audit::AuditEntityType::Passkey,
        Some(passkey.id),
        Some(&passkey.name),
        || {
            audit::details(audit::PasskeyAuditDetails {
                passkey_id: passkey.id,
                name: Some(&passkey.name),
                previous_name: Some(&previous.name),
                next_name: Some(&passkey.name),
                backup_eligible: Some(passkey.backup_eligible),
                backed_up: Some(passkey.backed_up),
                sign_count: None,
                last_used_at: None,
            })
        },
    )
    .await;
    tracing::debug!(
        user_id = user.id(),
        passkey_id = passkey.id,
        "auth passkey rename request completed"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(passkey)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/auth/passkeys/{id}",
    tag = "auth",
    operation_id = "delete_passkey",
    params(("id" = i64, Path, description = "Passkey ID")),
    responses(
        (status = 200, description = "Passkey deleted"),
        (status = 401, description = "Not authenticated"),
        (status = 404, description = "Passkey not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Removes one of the current user's passkeys and writes a deletion audit
/// record.
pub async fn delete_passkey(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let id = path.into_inner();
    tracing::debug!(
        user_id = user.id(),
        passkey_id = id,
        "auth passkey delete request received"
    );
    let passkey = passkey::find_for_user(state.get_ref(), id, user.id()).await?;
    let passkey_name = passkey.name.clone();
    if !passkey::delete_passkey(state.get_ref(), user.id(), id).await? {
        return Err(AsterError::record_not_found(format!("passkey #{id}")));
    }
    let audit_ctx = audit::AuditContext::from_request(&req, user.id());
    audit::log_with_details(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserPasskeyDelete,
        audit::AuditEntityType::Passkey,
        Some(id),
        Some(&passkey_name),
        || {
            audit::details(audit::PasskeyAuditDetails {
                passkey_id: passkey.id,
                name: Some(&passkey.name),
                previous_name: None,
                next_name: None,
                backup_eligible: Some(passkey.backup_eligible),
                backed_up: Some(passkey.backed_up),
                sign_count: None,
                last_used_at: passkey.last_used_at,
            })
        },
    )
    .await;
    tracing::debug!(
        user_id = user.id(),
        passkey_id = id,
        "auth passkey delete request completed"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/passkeys/login/start",
    tag = "auth",
    operation_id = "start_passkey_login",
    request_body = PasskeyLoginStartReq,
    responses(
        (status = 200, description = "Passkey login challenge", body = inline(ApiResponse<passkey::PasskeyLoginStartResp>)),
        (status = 401, description = "Invalid credentials"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Begins a passkey login, returning a WebAuthn assertion challenge scoped to
/// the optional identifier and conditional-mediation mode.
pub async fn start_passkey_login(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasskeyLoginStartReq>,
) -> Result<HttpResponse> {
    tracing::debug!(
        has_identifier = body.identifier.is_some(),
        conditional = body.conditional.unwrap_or(false),
        "auth passkey login start request received"
    );
    // Starting the ceremony sets no cookie: the check only refuses a start from another site, and
    // a request that names no source passes.
    let _source = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    let resp = passkey::start_login(
        state.get_ref(),
        body.identifier.as_deref(),
        body.conditional.unwrap_or(false),
    )
    .await?;
    tracing::debug!(flow_id = %resp.flow_id, "auth passkey login start request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(resp)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/passkeys/login/finish",
    tag = "auth",
    operation_id = "finish_passkey_login",
    request_body = PasskeyLoginFinishReq,
    responses(
        (status = 200, description = "Passkey login successful, tokens set in HttpOnly cookies", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 401, description = "Invalid credentials"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Verifies a passkey assertion, issues the session cookies, and writes a
/// login audit record.
pub async fn finish_passkey_login(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasskeyLoginFinishReq>,
) -> Result<HttpResponse> {
    tracing::debug!(flow_id = %body.flow_id, "auth passkey login finish request received");
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    let result = passkey::finish_login(
        state.get_ref(),
        &body.flow_id,
        body.credential.clone(),
        checked,
        &req,
    )
    .await?;
    let user_id = result.session.account().get();
    let audit_ctx = audit::AuditContext::from_request(&req, user_id);
    audit::log_with_details(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserPasskeyLogin,
        audit::AuditEntityType::Passkey,
        Some(result.passkey_id),
        Some(&result.passkey_name),
        || {
            audit::details(audit::PasskeyAuditDetails {
                passkey_id: result.passkey_id,
                name: Some(&result.passkey_name),
                previous_name: None,
                next_name: None,
                backup_eligible: None,
                backed_up: None,
                sign_count: None,
                last_used_at: None,
            })
        },
    )
    .await;

    tracing::debug!(
        user_id,
        passkey_id = result.passkey_id,
        "auth passkey login finish request completed"
    );
    authenticated_response(state.get_ref(), &req, &result.session)
}

fn passkey_info_audit_details(passkey: &passkey::PasskeyInfo) -> Option<serde_json::Value> {
    audit::details(audit::PasskeyAuditDetails {
        passkey_id: passkey.id,
        name: Some(&passkey.name),
        previous_name: None,
        next_name: None,
        backup_eligible: Some(passkey.backup_eligible),
        backed_up: Some(passkey.backed_up),
        sign_count: Some(passkey.sign_count),
        last_used_at: passkey.last_used_at,
    })
}
