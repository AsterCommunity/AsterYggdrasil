//! Administrator texture library routes.

use actix_web::{HttpRequest, HttpResponse, web};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer};
use validator::Validate;

use crate::api::dto::textures::{
    CreateMinecraftTextureTagReq, HandleTextureReportReq, ReviewTextureLibraryTextureReq,
    UpdateMinecraftTextureTagReq,
};
use crate::api::dto::validation::validate_request;
use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::api::routes::texture_images::{
    serve_texture_image, serve_texture_preview, texture_preview_accepted,
};
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::texture::{AdminTextureLibraryListFilter, AdminTextureReportListFilter};
use crate::services::{auth::local, ops::audit, texture};
use aster_forge_api::{LimitQuery, parse_datetime_id_cursor, parse_sort_order_name_id_cursor};
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureLibraryStatus, yggdrasil::MinecraftTextureReportReason,
    yggdrasil::MinecraftTextureReportStatus, yggdrasil::MinecraftTextureType,
    yggdrasil::TextureTagSearchMethod,
};

#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor, SortOrderNameIdCursor};

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Filter and cursor query for the admin texture library listing.
pub struct AdminTextureLibraryTextureQuery {
    /// Text search over the texture's display name, tag names, and uploader's
    /// username and display name, matched as one case-insensitive substring.
    /// When set, results are ordered by relevance (display name, then tag,
    /// then uploader match), then newest first; blank means no search.
    #[validate(length(
        max = 96,
        code = "validation.query_too_long",
        message = "q must not exceed 96 characters"
    ))]
    pub q: Option<String>,
    /// Free-text search keyword (max 96 characters).
    #[validate(length(
        max = 96,
        code = "validation.query_too_long",
        message = "keyword must not exceed 96 characters"
    ))]
    pub keyword: Option<String>,
    /// Restrict results to one texture type (e.g. skin, cape).
    pub texture_type: Option<MinecraftTextureType>,
    /// Restrict results to one library review status.
    pub library_status: Option<MinecraftTextureLibraryStatus>,
    /// Restrict results to published or unpublished textures.
    pub published: Option<bool>,
    /// Comma-separated texture tag IDs (max 16) to filter by.
    #[serde(default, deserialize_with = "deserialize_tag_id_sequence")]
    #[validate(length(
        max = 16,
        code = "texture_library.too_many_tags",
        message = "tag_ids must not contain more than 16 items"
    ))]
    pub tag_ids: Vec<i64>,
    /// How the tag filters combine (any or all).
    #[serde(default)]
    pub tag_search_method: TextureTagSearchMethod,
    /// Datetime-id cursor: last updated timestamp of the previous page.
    pub after_updated_at: Option<DateTime<Utc>>,
    /// Datetime-id cursor: ID of the last item on the previous page.
    pub after_id: Option<i64>,
    /// Relevance rank of the last item on the previous page (`next_cursor.rank`);
    /// required with `q` when paginating, rejected without it.
    pub after_rank: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Filter and cursor query for the admin texture report listing.
pub struct AdminTextureReportQuery {
    /// Restrict results to one report handling status.
    pub status: Option<MinecraftTextureReportStatus>,
    /// Restrict results to one report reason.
    pub reason: Option<MinecraftTextureReportReason>,
    /// Restrict results to reports of a single texture.
    #[validate(range(
        min = 1,
        code = "texture_report.texture_id_invalid",
        message = "texture_id must be positive"
    ))]
    pub texture_id: Option<i64>,
    /// Datetime-id cursor: created timestamp of the previous page.
    pub after_created_at: Option<DateTime<Utc>>,
    /// Datetime-id cursor: ID of the last item on the previous page.
    pub after_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Cursor query for the admin texture tag listing, ordered by sort order,
/// name, then ID.
pub struct AdminTextureLibraryTagQuery {
    /// Sort-order value of the last item on the previous page.
    pub after_sort_order: Option<i32>,
    /// Name of the last item on the previous page.
    pub after_name: Option<String>,
    /// ID of the last item on the previous page.
    pub after_id: Option<i64>,
}

fn deserialize_tag_id_sequence<'de, D>(deserializer: D) -> std::result::Result<Vec<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    raw.split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value.parse::<i64>().map_err(|_| {
                serde::de::Error::custom("tag_ids must be a comma-separated integer sequence")
            })
        })
        .collect()
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/texture-library/reports",
    tag = "admin",
    operation_id = "admin_list_texture_library_reports",
    params(LimitQuery, AdminTextureReportQuery),
    responses(
        (status = 200, description = "Texture library reports", body = inline(ApiResponse<CursorPage<texture::TextureReportInfo, DateTimeIdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists texture library reports with status/reason/texture filters and
/// datetime-id cursor pagination, for moderation triage.
pub async fn list_texture_library_reports(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<AdminTextureReportQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let cursor =
        parse_datetime_id_cursor(query.after_created_at, query.after_id, "texture report")?;
    let reports = texture::list_admin_texture_library_reports_cursor(
        state.get_ref(),
        page.limit_or(50, 100),
        AdminTextureReportListFilter {
            status: query.status,
            reason: query.reason,
            texture_id: query.texture_id,
        },
        cursor,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(reports)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/texture-library/reports/{report_id}",
    tag = "admin",
    operation_id = "admin_get_texture_library_report",
    params(("report_id" = i64, Path, description = "Texture report ID")),
    responses(
        (status = 200, description = "Texture library report detail", body = inline(ApiResponse<texture::TextureReportInfo>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Report not found"),
    ),
    security(("bearer" = [])),
)]
/// Returns a single texture library report, including the reported texture
/// metadata.
pub async fn get_texture_library_report(
    state: web::Data<AppState>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let report =
        texture::get_admin_texture_library_report(state.get_ref(), path.into_inner()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(report)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/texture-library/reports/{report_id}/accept",
    tag = "admin",
    operation_id = "admin_accept_texture_library_report",
    request_body = HandleTextureReportReq,
    params(("report_id" = i64, Path, description = "Texture report ID")),
    responses(
        (status = 200, description = "Accepted texture report", body = inline(ApiResponse<texture::TextureReportInfo>)),
        (status = 400, description = "Invalid report state"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Report not found"),
    ),
    security(("bearer" = [])),
)]
/// Accepts a texture report as valid (the reported content is upheld),
/// recording the moderator decision in the audit log.
pub async fn accept_texture_library_report(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<HandleTextureReportReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let handler = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let report = texture::accept_texture_library_report(
        state.get_ref(),
        handler.id(),
        path.into_inner(),
        body.admin_note.clone(),
    )
    .await?;
    log_texture_report_audit(
        state.get_ref(),
        &req,
        handler.id(),
        audit::AuditAction::MinecraftTextureReportAccept,
        &report,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(report)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/texture-library/reports/{report_id}/reject",
    tag = "admin",
    operation_id = "admin_reject_texture_library_report",
    request_body = HandleTextureReportReq,
    params(("report_id" = i64, Path, description = "Texture report ID")),
    responses(
        (status = 200, description = "Rejected texture report", body = inline(ApiResponse<texture::TextureReportInfo>)),
        (status = 400, description = "Invalid report state"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Report not found"),
    ),
    security(("bearer" = [])),
)]
/// Dismisses a texture report as invalid, recording the moderator decision
/// in the audit log.
pub async fn reject_texture_library_report(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<HandleTextureReportReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let handler = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let report = texture::reject_texture_library_report(
        state.get_ref(),
        handler.id(),
        path.into_inner(),
        body.admin_note.clone(),
    )
    .await?;
    log_texture_report_audit(
        state.get_ref(),
        &req,
        handler.id(),
        audit::AuditAction::MinecraftTextureReportReject,
        &report,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(report)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/texture-library/textures",
    tag = "admin",
    operation_id = "admin_list_texture_library_textures",
    params(LimitQuery, AdminTextureLibraryTextureQuery),
    responses(
        (status = 200, description = "Texture library moderation textures", body = inline(ApiResponse<CursorPage<texture::PublicTextureLibraryTextureMetadata, texture::TextureListCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists library textures for moderation with type/status/published
/// tag, keyword filters and text search `q` (relevance-ranked), using keyset
/// cursor pagination.
pub async fn list_texture_library_textures(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<AdminTextureLibraryTextureQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let limit = page.limit_or(50, 100);
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let cursor = texture::TextureListCursor::parse_after(
        search.is_some(),
        query.after_updated_at,
        query.after_id,
        query.after_rank,
    )?;
    let keyword = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let filter = AdminTextureLibraryListFilter {
        texture_type: query.texture_type,
        library_status: query.library_status,
        published: query.published,
        tag_ids: query.tag_ids.clone(),
        tag_search_method: query.tag_search_method,
        keyword,
        search,
    };
    let page =
        texture::list_admin_texture_library_textures_cursor(state.get_ref(), limit, cursor, filter)
            .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(page)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/texture-library/textures/{texture_id}",
    tag = "admin",
    operation_id = "admin_get_texture_library_texture",
    params(("texture_id" = i64, Path, description = "Texture ID")),
    responses(
        (status = 200, description = "Texture library moderation texture", body = inline(ApiResponse<texture::PublicTextureLibraryTextureMetadata>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found"),
    ),
    security(("bearer" = [])),
)]
/// Returns a single library texture's metadata for the moderation view.
pub async fn get_texture_library_texture(
    state: web::Data<AppState>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let texture =
        texture::get_admin_texture_library_texture(state.get_ref(), path.into_inner()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/texture-library/rounds/{round_id}/approve",
    tag = "admin",
    operation_id = "admin_approve_texture_library_texture",
    request_body = ReviewTextureLibraryTextureReq,
    params(("round_id" = i64, Path, description = "Review round ID")),
    responses(
        (status = 200, description = "Approved texture", body = inline(ApiResponse<texture::PublicTextureLibraryTextureMetadata>)),
        (status = 400, description = "Invalid texture state"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found"),
    ),
    security(("bearer" = [])),
)]
/// Approves a library texture with an optional review note and tag
/// assignments, recording the reviewer decision in the audit log.
pub async fn approve_texture_library_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<ReviewTextureLibraryTextureReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let reviewer = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let texture = texture::approve_texture_library_texture(
        state.get_ref(),
        reviewer.id(),
        path.into_inner(),
        body.review_note.clone(),
        body.tag_ids.as_deref(),
    )
    .await?;
    log_texture_library_review_audit(
        state.get_ref(),
        &req,
        reviewer.id(),
        audit::AuditAction::MinecraftTextureLibraryApprove,
        &texture,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/texture-library/rounds/{round_id}/reject",
    tag = "admin",
    operation_id = "admin_reject_texture_library_texture",
    request_body = ReviewTextureLibraryTextureReq,
    params(("round_id" = i64, Path, description = "Review round ID")),
    responses(
        (status = 200, description = "Rejected texture", body = inline(ApiResponse<texture::PublicTextureLibraryTextureMetadata>)),
        (status = 400, description = "Invalid texture state or review note"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found"),
    ),
    security(("bearer" = [])),
)]
/// Rejects a library texture with a required review note, recording the
/// reviewer decision in the audit log.
pub async fn reject_texture_library_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<ReviewTextureLibraryTextureReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let reviewer = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let texture = texture::reject_texture_library_texture(
        state.get_ref(),
        reviewer.id(),
        path.into_inner(),
        body.review_note.clone(),
    )
    .await?;
    log_texture_library_review_audit(
        state.get_ref(),
        &req,
        reviewer.id(),
        audit::AuditAction::MinecraftTextureLibraryReject,
        &texture,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/texture-library/rounds/{round_id}/unpublish",
    tag = "admin",
    operation_id = "admin_unpublish_texture_library_texture",
    request_body = ReviewTextureLibraryTextureReq,
    params(("round_id" = i64, Path, description = "Review round ID")),
    responses(
        (status = 200, description = "Unpublished texture", body = inline(ApiResponse<texture::PublicTextureLibraryTextureMetadata>)),
        (status = 400, description = "Invalid texture state"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found"),
    ),
    security(("bearer" = [])),
)]
/// Withdraws an already published library texture from public availability
/// with a review note, releasing every profile binding of the texture and
/// recording the action with the released count in the audit log.
pub async fn unpublish_texture_library_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<ReviewTextureLibraryTextureReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let reviewer = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let unpublished = texture::unpublish_texture_library_texture(
        state.get_ref(),
        reviewer.id(),
        path.into_inner(),
        body.review_note.clone(),
    )
    .await?;
    log_texture_library_unpublish_audit(state.get_ref(), &req, reviewer.id(), &unpublished).await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(unpublished.texture)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/admin/texture-library/textures/{texture_id}",
    tag = "admin",
    operation_id = "admin_delete_texture_library_texture",
    params(("texture_id" = i64, Path, description = "Texture ID")),
    responses(
        (status = 204, description = "Deleted texture library texture"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found"),
    ),
    security(("bearer" = [])),
)]
/// Permanently removes a library texture and its profile bindings, recording
/// the removed binding count in the audit log.
pub async fn delete_texture_library_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let actor = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let deleted = texture::delete_texture_library_texture(
        state.get_ref(),
        aster_forge_auth::AccountId::new(actor.id()),
        path.into_inner(),
    )
    .await
    .inspect_err(|error| tracing::warn!(?error, "admin texture library delete failed"))
    .map_err(texture_library_delete_error_to_api_error)?;
    log_texture_library_delete_audit(state.get_ref(), &req, actor.id(), &deleted).await;
    Ok(HttpResponse::NoContent().finish())
}

async fn log_texture_library_review_audit(
    state: &AppState,
    req: &HttpRequest,
    reviewer_user_id: i64,
    action: audit::AuditAction,
    texture: &texture::PublicTextureLibraryTextureMetadata,
) {
    let ctx = audit::AuditContext::from_request(req, reviewer_user_id);
    audit::log_with_details(
        state,
        &ctx,
        action,
        audit::AuditEntityType::MinecraftTexture,
        Some(texture.id),
        Some(&texture.name),
        || {
            audit::details(audit::MinecraftTextureAuditDetails {
                profile_uuid: "",
                profile_name: "",
                texture_type: texture.texture_type,
                texture_hash: Some(&texture.hash),
                texture_model: Some(texture.texture_model),
                width: Some(texture.width),
                height: Some(texture.height),
                file_size: Some(texture.file_size),
                library_status: Some(texture.library_status),
                review_note: texture.library_review_note.as_deref(),
            })
        },
    )
    .await;
}

async fn log_texture_library_unpublish_audit(
    state: &AppState,
    req: &HttpRequest,
    reviewer_user_id: i64,
    unpublished: &texture::UnpublishedTextureLibraryTexture,
) {
    let texture = &unpublished.texture;
    let ctx = audit::AuditContext::from_request(req, reviewer_user_id);
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::MinecraftTextureLibraryUnpublish,
        audit::AuditEntityType::MinecraftTexture,
        Some(texture.id),
        Some(&texture.name),
        || {
            audit::details(serde_json::json!({
                "profile_uuid": "",
                "profile_name": "",
                "texture_type": texture.texture_type,
                "texture_hash": texture.hash,
                "texture_model": texture.texture_model,
                "width": texture.width,
                "height": texture.height,
                "file_size": texture.file_size,
                "library_status": texture.library_status,
                "review_note": texture.library_review_note,
                "released_profile_binding_count": unpublished.released_profile_binding_count,
            }))
        },
    )
    .await;
}

async fn log_texture_library_delete_audit(
    state: &AppState,
    req: &HttpRequest,
    actor_user_id: i64,
    deleted: &texture::DeletedTextureLibraryTexture,
) {
    let texture = &deleted.texture;
    let ctx = audit::AuditContext::from_request(req, actor_user_id);
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::MinecraftTextureDelete,
        audit::AuditEntityType::MinecraftTexture,
        Some(texture.id),
        Some(&texture.name),
        || {
            audit::details(serde_json::json!({
                "profile_uuid": "",
                "profile_name": "",
                "texture_type": texture.texture_type,
                "texture_hash": texture.hash,
                "texture_model": texture.texture_model,
                "width": texture.width,
                "height": texture.height,
                "file_size": texture.file_size,
                "library_status": texture.library_status,
                "profile_binding_count": deleted.deleted_profile_binding_count,
            }))
        },
    )
    .await;
}

fn texture_library_delete_error_to_api_error(error: texture::TextureError) -> AsterError {
    match error.kind() {
        texture::TextureErrorKind::NotFound => AsterError::record_not_found_code(
            AsterErrorCode::TextureLibraryTextureNotFound,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::Storage => AsterError::internal_error_code(
            AsterErrorCode::MinecraftTextureStoreFailed,
            error.protocol_message(),
        ),
        // Database and other internal failures are not object storage failures;
        // the response stays generic and the original error is logged server-side.
        texture::TextureErrorKind::Internal => AsterError::internal_error(error.protocol_message()),
        // The texture's owner is not the signed-in staff's to manage.
        texture::TextureErrorKind::ForbiddenProfile => error.into_internal_error(),
        texture::TextureErrorKind::InvalidTextureType
        | texture::TextureErrorKind::UploadDisabled
        | texture::TextureErrorKind::UserBanForbidden
        | texture::TextureErrorKind::InvalidToken
        | texture::TextureErrorKind::InvalidContentType
        | texture::TextureErrorKind::MissingFile
        | texture::TextureErrorKind::InvalidPng
        | texture::TextureErrorKind::InvalidDimensions
        | texture::TextureErrorKind::InvalidDisplayName
        | texture::TextureErrorKind::LibraryWithdrawn
        | texture::TextureErrorKind::LimitExceeded => {
            AsterError::internal_error(error.protocol_message())
        }
    }
}

async fn log_texture_report_audit(
    state: &AppState,
    req: &HttpRequest,
    actor_user_id: i64,
    action: audit::AuditAction,
    report: &texture::TextureReportInfo,
) {
    let ctx = audit::AuditContext::from_request(req, actor_user_id);
    let texture_name = report
        .texture
        .as_ref()
        .map(|texture| texture.name.as_str())
        .or(report.texture_snapshot.display_name.as_deref())
        .or(Some(report.texture_snapshot.hash.as_str()));
    audit::log_with_details(
        state,
        &ctx,
        action,
        audit::AuditEntityType::MinecraftTexture,
        Some(report.texture_id),
        texture_name,
        || {
            audit::details(audit::MinecraftTextureReportAuditDetails {
                texture_id: report.texture_id,
                report_id: report.id,
                reason: report.reason,
                report_status: report.status,
                library_status: report
                    .texture
                    .as_ref()
                    .map(|texture| texture.library_status),
            })
        },
    )
    .await;
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/texture-library/tags",
    tag = "admin",
    operation_id = "admin_list_texture_library_tags",
    params(LimitQuery, AdminTextureLibraryTagQuery),
    responses(
        (status = 200, description = "Texture library tags", body = inline(ApiResponse<CursorPage<texture::MinecraftTextureTagInfo, SortOrderNameIdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists texture library tags ordered by sort order then name, using a
/// composite cursor pagination.
pub async fn list_texture_library_tags(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<AdminTextureLibraryTagQuery>,
) -> Result<HttpResponse> {
    let limit = page.limit_or(50, 100);
    let after = parse_sort_order_name_id_cursor(
        query.after_sort_order,
        query.after_name.clone(),
        query.after_id,
        "texture tag",
    )?;
    let tags =
        texture::list_texture_library_tags_paginated(state.get_ref(), limit, after, None).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(tags)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/admin/texture-library/tags",
    tag = "admin",
    operation_id = "admin_create_texture_library_tag",
    request_body = CreateMinecraftTextureTagReq,
    responses(
        (status = 200, description = "Created texture library tag", body = inline(ApiResponse<texture::MinecraftTextureTagInfo>)),
        (status = 400, description = "Invalid or duplicate tag"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Creates a texture library tag with name, color, and sort order; duplicate
/// names are rejected.
pub async fn create_texture_library_tag(
    state: web::Data<AppState>,
    body: web::Json<CreateMinecraftTextureTagReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let tag = texture::create_texture_library_tag(
        state.get_ref(),
        &body.name,
        &body.color,
        body.sort_order,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(tag)))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/admin/texture-library/tags/{tag_id}",
    tag = "admin",
    operation_id = "admin_update_texture_library_tag",
    request_body = UpdateMinecraftTextureTagReq,
    params(("tag_id" = i64, Path, description = "Texture library tag ID")),
    responses(
        (status = 200, description = "Updated texture library tag", body = inline(ApiResponse<texture::MinecraftTextureTagInfo>)),
        (status = 400, description = "Invalid or duplicate tag"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Tag not found"),
    ),
    security(("bearer" = [])),
)]
/// Updates a texture library tag's name, color, or sort order; fields left
/// absent keep their current value.
pub async fn update_texture_library_tag(
    state: web::Data<AppState>,
    path: web::Path<i64>,
    body: web::Json<UpdateMinecraftTextureTagReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let tag = texture::update_texture_library_tag(
        state.get_ref(),
        path.into_inner(),
        body.name.as_deref(),
        body.color.as_deref(),
        body.sort_order,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(tag)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/admin/texture-library/tags/{tag_id}",
    tag = "admin",
    operation_id = "admin_delete_texture_library_tag",
    params(("tag_id" = i64, Path, description = "Texture library tag ID")),
    responses(
        (status = 204, description = "Deleted texture library tag"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Tag not found"),
    ),
    security(("bearer" = [])),
)]
/// Deletes a texture library tag, detaching it from the textures that
/// reference it.
pub async fn delete_texture_library_tag(
    state: web::Data<AppState>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    texture::delete_texture_library_tag(state.get_ref(), path.into_inner()).await?;
    Ok(HttpResponse::NoContent().finish())
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/textures/{texture_id}/image",
    tag = "admin",
    operation_id = "admin_get_texture_image",
    params(("texture_id" = i64, Path, description = "Texture library texture ID")),
    responses(
        (status = 200, description = "Texture PNG bytes", content_type = "image/png"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found"),
    ),
    security(("bearer" = [])),
)]
/// Serves the full PNG bytes of one texture library texture for moderation,
/// whatever its review state: reviewers must see PendingReview, Rejected, and
/// Withdrawn content exactly as they must see Published content. The admin
/// panel's site-scoped image endpoint; responses are private and never
/// shared-cacheable.
pub async fn get_admin_texture_image(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    tracing::debug!(texture_id, "admin loading texture image");
    let image = texture::admin_texture_image(state.get_ref(), texture_id).await?;
    serve_texture_image(&req, image)
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/textures/{texture_id}/preview",
    tag = "admin",
    operation_id = "admin_get_texture_preview",
    params(("texture_id" = i64, Path, description = "Texture library texture ID")),
    responses(
        (status = 200, description = "Cached texture preview PNG bytes", content_type = "image/png"),
        (status = 202, description = "Preview generation is queued or running; retry after the indicated delay"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Texture not found, or the texture has no preview (capes)"),
    ),
    security(("bearer" = [])),
)]
/// Serves the rendered preview PNG of one texture library texture for
/// moderation, whatever its review state. Answers 202 with `Retry-After`
/// while the preview render is still queued or running.
pub async fn get_admin_texture_preview(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    tracing::debug!(texture_id, "admin loading texture preview");
    match texture::admin_texture_preview(state.get_ref(), texture_id).await? {
        texture::TexturePreviewLookup::Ready(preview) => serve_texture_preview(&req, preview),
        texture::TexturePreviewLookup::Accepted => Ok(texture_preview_accepted()),
    }
}
