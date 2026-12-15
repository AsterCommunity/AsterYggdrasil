//! Administrator audit log API routes.

use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::ops::audit;
use actix_web::http::header::ContentDisposition;
use actix_web::{HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_forge_api::{LimitQuery, parse_datetime_id_cursor};
use futures::TryStreamExt as _;

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/audit-logs",
    tag = "admin",
    operation_id = "list_audit_logs",
    params(LimitQuery, audit::AuditLogFilterQuery),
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
) -> Result<HttpResponse> {
    let filters = audit::AuditLogFilters::from_query(&query);
    let cursor = parse_datetime_id_cursor(query.after_created_at, query.after_id, "audit log")?;
    // Admin views must see just-admitted records; the shared query skips the
    // flush so self-service views do not pay it.
    audit::flush_audit_writer(state.audit_writer()).await;
    let page = audit::query(
        state.get_ref(),
        filters,
        page.limit_or(50, aster_forge_audit::PAGE_LIMIT_MAX),
        cursor,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(page)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/audit-logs/export",
    tag = "admin",
    operation_id = "export_audit_logs",
    params(audit::AuditLogFilterQuery),
    responses(
        (status = 200, description = "UTF-8 CSV stream of every matching entry, newest first", content_type = "text/csv"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Streams every audit log entry matching the filters as a CSV file, newest first. The cursor
/// anchors of the filter query do not apply: the export has no pages.
pub async fn export_audit_logs(
    state: web::Data<AppState>,
    query: web::Query<audit::AuditLogFilterQuery>,
) -> Result<HttpResponse> {
    let filters = audit::AuditLogFilters::from_query(&query);
    let export = audit::export_csv(state.get_ref(), &filters).await?;
    Ok(HttpResponse::Ok()
        .content_type("text/csv; charset=utf-8")
        .insert_header(ContentDisposition::attachment(audit::AUDIT_CSV_FILE_NAME))
        .streaming(audit::csv_chunks(export).map_ok(web::Bytes::from)))
}
