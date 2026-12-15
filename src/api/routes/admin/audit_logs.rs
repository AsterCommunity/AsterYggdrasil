//! Administrator audit log API routes.

use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::ops::audit;
use actix_web::{HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_forge_api::{LimitQuery, parse_datetime_id_cursor};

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
