//! Administrator audit log API routes.

use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::ops::audit;
use actix_web::http::header;
use actix_web::{HttpResponse, web};
use aster_forge_api::{CreatedAtCursorQuery, LimitQuery, parse_datetime_id_cursor};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor};

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/audit-logs",
    tag = "admin",
    operation_id = "list_audit_logs",
    params(LimitQuery, audit::AuditLogFilterQuery, CreatedAtCursorQuery),
    responses(
        (status = 200, description = "Audit log entries", body = inline(ApiResponse<CursorPage<audit::AuditLogEntry, DateTimeIdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists audit log entries with optional filters (actor, action, entity type)
/// and datetime-id cursor pagination.
pub async fn list_audit_logs(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<audit::AuditLogFilterQuery>,
    cursor_query: web::Query<CreatedAtCursorQuery>,
) -> Result<HttpResponse> {
    let filters = audit::AuditLogFilters::from_query(&query);
    let cursor = parse_datetime_id_cursor(
        cursor_query.after_created_at,
        cursor_query.after_id,
        "audit log",
    )?;
    // Admin views must see just-admitted records; the shared query skips the
    // flush so self-service views do not pay it.
    audit::flush_audit_writer(state.audit_writer()).await;
    let page = audit::query(state.get_ref(), filters, page.limit_or(50, 200), cursor).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(page)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/audit-logs/export",
    tag = "admin",
    operation_id = "export_audit_logs",
    params(audit::AuditLogFilterQuery),
    responses(
        (status = 200, description = "UTF-8 CSV (with a byte order mark) of the matching audit log entries, newest first, at most 100000 rows; `X-Audit-Export-Rows` carries the matched row count", content_type = "text/csv"),
        (status = 400, description = "More than 100000 entries match the filters"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Streams the audit log entries matching the listing's filters as a CSV
/// attachment, newest first, one page at a time.
pub async fn export_audit_logs(
    state: web::Data<AppState>,
    query: web::Query<audit::AuditLogFilterQuery>,
) -> Result<HttpResponse> {
    let filters = audit::AuditLogFilters::from_query(&query);
    let download = audit::prepare_csv_export(state.get_ref(), &filters).await?;
    Ok(HttpResponse::Ok()
        .content_type("text/csv; charset=utf-8")
        .insert_header((
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", download.file_name()),
        ))
        .insert_header((header::CACHE_CONTROL, "no-store"))
        .insert_header(("X-Audit-Export-Rows", download.total().to_string()))
        .streaming(download.into_stream()))
}
