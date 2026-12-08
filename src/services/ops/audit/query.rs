use std::collections::{HashMap, HashSet};

use super::filters::AuditLogFilters;
use super::models::{AuditLogEntry, AuditUserSummary};
use super::presentation::build_audit_presentation;
use crate::db::repository::{audit_log_repo, user_repo};
use crate::runtime::{DatabaseRuntimeState, SharedRuntimeState};
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_yggdrasil_model::types::audit_log::AuditLogRecord;

/// Best-effort drain so queries observe just-admitted records.
pub async fn flush_audit_writer(writer: &aster_forge_audit::AuditWriter) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    if let Err(error) = writer.flush(deadline).await {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "audit writer flush before query failed"
        );
    }
}

async fn build_audit_entries<S: DatabaseRuntimeState>(
    state: &S,
    entries: Vec<AuditLogRecord>,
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
        let presentation = build_audit_presentation(
            model.action,
            model.entity_type,
            model.entity_id,
            model.entity_name.as_deref(),
            model.details.as_deref(),
        );

        items.push(AuditLogEntry {
            id: model.id,
            user_id: model.user_id,
            user: users.get(&model.user_id).cloned(),
            action: model.action,
            entity_type: model.entity_type,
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
        &state.forge_stores().audit_logs,
        audit_log_repo::AuditLogQuery {
            user_id: filters.user_id,
            action: filters.action.as_deref(),
            entity_type: filters.entity_type,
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
    const SECONDS_PER_DAY: u64 = 86_400;
    let retention_days = state
        .runtime_config()
        .get_i64("audit_log_retention_days")
        .and_then(|days| u64::try_from(days).ok())
        .filter(|days| *days > 0)
        .unwrap_or(90);
    // The store subtracts the retention from its own clock reading.
    let retention = std::time::Duration::from_secs(retention_days.saturating_mul(SECONDS_PER_DAY));
    Ok(state
        .forge_stores()
        .audit_logs
        .delete_expired(retention)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::super::context::AuditContext;
    use super::super::filters::{AuditLogFilterQuery, AuditLogFilters};
    use super::super::manager::{AuditLogInput, log_with_writer_and_config};
    use super::{flush_audit_writer, query};
    use crate::config::RuntimeConfig;
    use crate::runtime::AppState;
    use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

    async fn build_test_state() -> AppState {
        crate::runtime::test_support::setup_state().await
    }

    /// Writes one audit row per `AuditEntityType` variant through the full
    /// manager write path, each carrying a distinct entity id.
    async fn write_one_row_per_entity_type(state: &AppState) {
        let ctx = AuditContext::system();
        let runtime_config = RuntimeConfig::default();
        for (index, entity_type) in AuditEntityType::ALL.iter().enumerate() {
            log_with_writer_and_config(
                state.audit_writer(),
                &runtime_config,
                AuditLogInput {
                    ctx: &ctx,
                    action: AuditAction::SystemSetup,
                    entity_type: *entity_type,
                    entity_id: Some(i64::try_from(index).unwrap() + 1),
                    entity_name: Some("round-trip"),
                },
                || None,
            )
            .await;
        }
        flush_audit_writer(state.audit_writer()).await;
    }

    fn unfiltered() -> AuditLogFilters {
        AuditLogFilters {
            user_id: None,
            action: None,
            entity_type: None,
            entity_id: None,
            after: None,
            before: None,
        }
    }

    #[test]
    fn wire_values_round_trip_through_parse_and_serde() {
        for entity_type in AuditEntityType::ALL {
            let wire = entity_type.as_str();
            assert_eq!(AuditEntityType::from_str_name(wire), Some(entity_type));
            let deserialized: AuditEntityType =
                serde_json::from_value(serde_json::to_value(entity_type).unwrap()).unwrap();
            assert_eq!(deserialized, entity_type);
            assert_eq!(deserialized.as_str(), wire);
        }
    }

    #[tokio::test]
    async fn entity_type_filter_round_trips_every_variant() {
        let state = build_test_state().await;
        write_one_row_per_entity_type(&state).await;

        for (index, entity_type) in AuditEntityType::ALL.iter().enumerate() {
            let filters = AuditLogFilters {
                entity_type: Some(*entity_type),
                ..unfiltered()
            };
            let page = query(&state, filters, 50, None)
                .await
                .unwrap_or_else(|error| {
                    panic!("filtering by {entity_type} should succeed: {error}");
                });

            assert_eq!(
                page.total, 1,
                "filtering by {entity_type} should match exactly the row written for it"
            );
            assert_eq!(page.items.len(), 1);
            assert_eq!(page.items[0].entity_type, *entity_type);
            assert_eq!(page.items[0].entity_id, Some(index as i64 + 1));
        }

        let all = query(&state, unfiltered(), 50, None).await.unwrap();
        assert_eq!(all.total, AuditEntityType::COUNT as u64);
    }

    #[tokio::test]
    async fn unparseable_query_entity_type_is_rejected_at_deserialization() {
        // The wire filter is an enum, so an unknown string can never become a
        // silent no-match filter; serde rejects it at the query boundary.
        let raw = serde_json::json!({ "entity_type": "ancient_unknown_entity" });
        let result: Result<AuditLogFilterQuery, _> = serde_json::from_value(raw);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn stored_unknown_entity_type_fails_the_query_instead_of_silent_drop() {
        let state = build_test_state().await;
        // Simulate a legacy row whose stored entity_type predates the enum.
        let store = &state.forge_stores.audit_logs;
        let _created =
            aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
                store
                    .create_in(
                        txn,
                        aster_forge_audit::AuditLogCreate {
                            idempotency_key:
                                aster_forge_utils::idempotency_key::IdempotencyKey::parse(
                                    "test:legacy-entity",
                                )
                                .unwrap(),
                            user_id: 0,
                            action: AuditAction::SystemSetup.as_str().to_string(),
                            entity_type: "ancient_unknown_entity".to_string(),
                            entity_id: None,
                            entity_name: Some("legacy".to_string()),
                            details: None,
                            ip_address: None,
                            user_agent: None,
                        },
                    )
                    .await
            })
            .await
            .expect("legacy wire-shaped row should insert");

        let result = query(&state, unfiltered(), 50, None).await;
        assert!(
            result.is_err(),
            "a row with an unknown stored entity_type must surface an error, not silently drop"
        );
    }
}
