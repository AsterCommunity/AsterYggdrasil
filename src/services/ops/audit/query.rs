use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::filters::AuditLogFilters;
use super::models::{AuditLogEntry, AuditUserSummary};
use super::presentation::build_audit_presentation;
use crate::errors::AsterError;
use crate::runtime::{
    AccountRuntimeState, AuditRuntimeState, DatabaseRuntimeState, SharedRuntimeState,
};
use crate::services::user::account::AccountUser;
use aster_forge_api::{CursorPage, DateTimeIdCursor, SortOrder};
use aster_forge_audit::{
    AuditLogCursor, AuditLogFilter, AuditLogOrder, AuditLogQuery, AuditLogSortValue,
};
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// Best-effort drain so queries observe just-admitted records.
pub async fn flush_audit_writer(writer: &aster_forge_audit::AuditWriter) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    if let Err(error) = writer.flush(deadline).await {
        tracing::warn!(?error, "audit writer flush before query failed");
    }
}

/// A stored row as the product reads it: its action and entity type parsed into the product's
/// enums. A row this release can't name fails the query rather than disappearing from it.
fn typed_entry(
    entry: aster_forge_audit::AuditLogEntry,
) -> crate::errors::Result<(
    aster_forge_audit::AuditLogEntry,
    AuditAction,
    AuditEntityType,
)> {
    let action = AuditAction::from_str_name(&entry.action).ok_or_else(|| {
        AsterError::internal_error(format!(
            "unsupported audit action in audit log row {}: {}",
            entry.id, entry.action
        ))
    })?;
    let entity_type = AuditEntityType::from_str_name(&entry.entity_type).ok_or_else(|| {
        AsterError::internal_error(format!(
            "unsupported audit entity type in audit log row {}: {}",
            entry.id, entry.entity_type
        ))
    })?;
    Ok((entry, action, entity_type))
}

async fn build_audit_entries<S: DatabaseRuntimeState + AccountRuntimeState>(
    state: &S,
    entries: Vec<aster_forge_audit::AuditLogEntry>,
) -> crate::errors::Result<Vec<AuditLogEntry>> {
    let entries = entries
        .into_iter()
        .map(typed_entry)
        .collect::<crate::errors::Result<Vec<_>>>()?;
    let user_ids = entries
        .iter()
        .map(|(entry, _, _)| entry.user_id)
        .filter(|user_id| *user_id > 0)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let users = AccountUser::find_many(state.reader_db(), state.accounts().accounts(), &user_ids)
        .await?
        .iter()
        .map(|(id, user)| (*id, AuditUserSummary::from(user)))
        .collect::<HashMap<_, _>>();

    let mut items = Vec::with_capacity(entries.len());
    for (entry, action, entity_type) in entries {
        let presentation = build_audit_presentation(
            action,
            entity_type,
            entry.entity_id,
            entry.entity_name.as_deref(),
            entry.details.as_deref(),
        );

        items.push(AuditLogEntry {
            id: entry.id,
            user_id: entry.user_id,
            user: users.get(&entry.user_id).cloned(),
            action,
            entity_type,
            entity_id: entry.entity_id,
            entity_name: entry.entity_name,
            details: entry.details,
            presentation,
            ip_address: entry.ip_address,
            user_agent: entry.user_agent,
            created_at: entry.created_at,
        });
    }

    Ok(items)
}

/// Runs an audit log query through Forge's audit store, newest first, with a
/// (created_at, id) cursor, and joins actor summaries.
///
/// Does not flush the buffered audit writer first: records admitted within
/// the last second may not be visible yet, which self-service views tolerate
/// and admin views handle by calling [`flush_audit_writer`] before querying.
pub async fn query<S: DatabaseRuntimeState + AuditRuntimeState + AccountRuntimeState>(
    state: &S,
    filters: AuditLogFilters,
    limit: u64,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> crate::errors::Result<CursorPage<AuditLogEntry, DateTimeIdCursor>> {
    let limit = limit.clamp(1, 200);
    let cursor = cursor.map(|(created_at, id)| AuditLogCursor {
        direction: SortOrder::Desc,
        value: AuditLogSortValue::CreatedAt(created_at),
        id,
    });
    let page = state
        .audit_store()
        .find_with_filters_cursor(AuditLogQuery {
            filter: AuditLogFilter {
                user_id: filters.user_id,
                action: filters.action.as_deref(),
                entity_type: filters.entity_type.map(AuditEntityType::as_str),
                entity_id: filters.entity_id,
                after: filters.after,
                before: filters.before,
            },
            order: AuditLogOrder::default(),
            limit,
            cursor: cursor.as_ref(),
        })
        .await?;
    // The query is in created_at order, so the store's cursor is too.
    let next_cursor = page
        .next_cursor
        .map(|cursor| match cursor.value {
            AuditLogSortValue::CreatedAt(value) => Ok(DateTimeIdCursor {
                value,
                id: cursor.id,
            }),
            other => Err(AsterError::internal_error(format!(
                "audit store returned a cursor outside created_at order: {:?}",
                other.key()
            ))),
        })
        .transpose()?;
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
/// (`audit_log_retention_days`, 180 days by default); returns the rows removed.
pub async fn cleanup_expired<S>(state: &S) -> crate::errors::Result<u64>
where
    S: SharedRuntimeState,
{
    let retention_days = aster_forge_utils::numbers::i64_to_u64(
        crate::config::audit::AUDIT_LOG_RETENTION_DAYS
            .read(&**state.runtime_config().values())?
            .get(),
        "audit_log_retention_days",
    )?;
    let retention = Duration::from_secs(retention_days.saturating_mul(SECONDS_PER_DAY));
    Ok(state.audit_store().delete_expired(retention).await?)
}

#[cfg(test)]
mod tests {
    use super::super::context::AuditContext;
    use super::super::filters::{AuditLogFilterQuery, AuditLogFilters};
    use super::super::manager::log;
    use super::{flush_audit_writer, query};
    use crate::runtime::{AppState, test_support};
    use aster_forge_audit::{AuditLogCreate, AuditLogCreateOutcome};
    use aster_forge_utils::idempotency_key::IdempotencyKey;
    use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

    /// Writes one audit row per `AuditEntityType` variant through the
    /// best-effort writer, each carrying a distinct entity id, and flushes it.
    async fn write_one_row_per_entity_type(state: &AppState) {
        let ctx = AuditContext::system();
        for (index, entity_type) in AuditEntityType::ALL.iter().enumerate() {
            log(
                state,
                &ctx,
                AuditAction::SystemSetup,
                *entity_type,
                Some(i64::try_from(index).unwrap() + 1),
                Some("round-trip"),
                None,
            )
            .await;
        }
        flush_audit_writer(state.audit_writer()).await;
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
        let state = test_support::setup_state().await;
        write_one_row_per_entity_type(&state).await;

        for (index, entity_type) in AuditEntityType::ALL.iter().enumerate() {
            let filters = AuditLogFilters {
                entity_type: Some(*entity_type),
                ..AuditLogFilters::default()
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
            assert_eq!(
                page.items[0].entity_id,
                Some(i64::try_from(index).unwrap() + 1)
            );
        }

        let all = query(&state, AuditLogFilters::default(), 50, None)
            .await
            .unwrap();
        assert_eq!(all.total, u64::try_from(AuditEntityType::COUNT).unwrap());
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
        let state = test_support::setup_state().await;
        // Simulate a legacy row whose stored entity_type predates the enum.
        let outcome =
            aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
                state
                    .audit_store()
                    .create_in(
                        txn,
                        AuditLogCreate {
                            idempotency_key: IdempotencyKey::parse("legacy-shaped-row").unwrap(),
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
                    .map_err(crate::errors::AsterError::from)
            })
            .await
            .expect("legacy wire-shaped row should insert");
        assert!(
            matches!(outcome, AuditLogCreateOutcome::Created(_)),
            "the legacy row is new, so the store creates it"
        );

        let result = query(&state, AuditLogFilters::default(), 50, None).await;
        assert!(
            result.is_err(),
            "a row with an unknown stored entity_type must surface an error, not silently drop"
        );
    }
}
