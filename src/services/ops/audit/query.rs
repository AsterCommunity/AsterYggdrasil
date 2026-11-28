use std::collections::{HashMap, HashSet};

use chrono::Utc;

use super::filters::AuditLogFilters;
use super::models::{AuditLogEntry, AuditUserSummary};
use super::presentation::build_audit_presentation;
use crate::db::repository::{audit_log_repo, user_repo};
use crate::runtime::{DatabaseRuntimeState, SharedRuntimeState};
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_yggdrasil_model::entities::audit_log;
use aster_yggdrasil_model::types::audit::AuditEntityType;

/// Best-effort drain so queries observe just-admitted records.
pub async fn flush_audit_writer(writer: &aster_forge_audit::AuditWriter) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    if let Err(error) = writer.flush(deadline).await {
        tracing::warn!(?error, "audit writer flush before query failed");
    }
}

async fn build_audit_entries<S: DatabaseRuntimeState>(
    state: &S,
    entries: Vec<audit_log::Model>,
) -> crate::errors::Result<Vec<AuditLogEntry>> {
    let user_ids = entries
        .iter()
        .map(|entry| entry.user_id)
        .filter(|user_id| *user_id > 0)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let users = user_repo::find_by_ids(state.reader_db(), &user_ids)
        .await?
        .into_iter()
        .map(|user| (user.id, AuditUserSummary::from(user)))
        .collect::<HashMap<_, _>>();

    let mut items = Vec::with_capacity(entries.len());
    for model in entries {
        let Some(entity_type) = AuditEntityType::from_str_name(&model.entity_type) else {
            tracing::warn!(
                audit_log_id = model.id,
                entity_type = %model.entity_type,
                "skipping audit log with unsupported entity_type"
            );
            continue;
        };

        let presentation = build_audit_presentation(
            model.action,
            entity_type,
            model.entity_id,
            model.entity_name.as_deref(),
            model.details.as_deref(),
        );

        items.push(AuditLogEntry {
            id: model.id,
            user_id: model.user_id,
            user: users.get(&model.user_id).cloned(),
            action: model.action,
            entity_type,
            entity_id: model.entity_id,
            entity_name: model.entity_name,
            details: model.details,
            presentation,
            ip_address: model.ip_address,
            user_agent: model.user_agent,
            created_at: model.created_at,
        });
    }

    Ok(items)
}

/// Runs an audit log query: pages through the repository with a
/// (created_at, id) cursor and joins actor summaries.
///
/// Does not flush the buffered audit writer first: records admitted within
/// the last second may not be visible yet, which self-service views tolerate
/// and admin views handle by calling [`flush_audit_writer`] before querying.
pub async fn query<S: DatabaseRuntimeState>(
    state: &S,
    filters: AuditLogFilters,
    limit: u64,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> crate::errors::Result<CursorPage<AuditLogEntry, DateTimeIdCursor>> {
    let limit = limit.clamp(1, 200);
    let page = audit_log_repo::find_with_filters_cursor(
        state.reader_db(),
        audit_log_repo::AuditLogQuery {
            user_id: filters.user_id,
            action: filters.action.as_deref(),
            entity_type: filters.entity_type.map(|entity_type| entity_type.as_str()),
            entity_id: filters.entity_id,
            after: filters.after,
            before: filters.before,
            limit,
            cursor,
        },
    )
    .await?;
    let next_cursor = if page.has_more {
        page.items.last().map(|entry| DateTimeIdCursor {
            value: entry.created_at,
            id: entry.id,
        })
    } else {
        None
    };
    let items = build_audit_entries(state, page.items).await?;
    Ok(CursorPage::new(items, page.total, limit, next_cursor))
}

/// Returns the most recent audit entries matching the filters, without
/// pagination; backs the admin overview activity feed.
///
/// Flushes the buffered writer first so the feed reflects just-admitted
/// records.
pub async fn recent<S: SharedRuntimeState>(
    state: &S,
    filters: AuditLogFilters,
    limit: u64,
) -> crate::errors::Result<Vec<AuditLogEntry>> {
    flush_audit_writer(state.audit_writer()).await;
    Ok(query(state, filters, limit, None).await?.items)
}

/// Deletes audit records older than the runtime-configured retention window
/// (`audit_log_retention_days`, defaulting to 90); returns the rows removed.
pub async fn cleanup_expired<S>(state: &S) -> crate::errors::Result<u64>
where
    S: SharedRuntimeState,
{
    let retention_days = state
        .runtime_config()
        .get_i64("audit_log_retention_days")
        .filter(|days| *days > 0)
        .unwrap_or(90);
    let cutoff = Utc::now() - chrono::Duration::days(retention_days);
    audit_log_repo::delete_before(state.writer_db(), cutoff).await
}
