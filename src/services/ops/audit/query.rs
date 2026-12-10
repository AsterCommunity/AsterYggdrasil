use std::collections::{HashMap, HashSet};

use chrono::Utc;

use super::filters::AuditLogFilters;
use super::models::{AuditLogEntry, AuditUserSummary};
use super::presentation::build_audit_presentation;
use crate::db::repository::{audit_log_repo, user_repo};
use crate::runtime::{DatabaseRuntimeState, SharedRuntimeState};
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_yggdrasil_model::entities::audit_log;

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
        state.reader_db(),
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
/// (`audit_log_retention_days`, 180 days by default); returns the rows removed.
pub async fn cleanup_expired<S>(state: &S) -> crate::errors::Result<u64>
where
    S: SharedRuntimeState,
{
    let retention_days: i64 = crate::config::definitions::AUDIT_LOG_RETENTION_DAYS
        .read(&**state.runtime_config().values())?
        .get();
    let cutoff = Utc::now() - chrono::Duration::days(retention_days);
    audit_log_repo::delete_before(state.writer_db(), cutoff).await
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use sea_orm::DatabaseConnection;

    use super::super::context::AuditContext;
    use super::super::filters::{AuditLogFilterQuery, AuditLogFilters};
    use super::super::manager::{AuditLogInput, log_with_db_and_config};
    use super::query;
    use crate::config::RuntimeConfig;
    use crate::runtime::DatabaseRuntimeState;
    use aster_forge_db::DatabaseConfig;
    use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

    struct QueryState {
        db: DatabaseConnection,
    }

    impl DatabaseRuntimeState for QueryState {
        fn writer_db(&self) -> &DatabaseConnection {
            &self.db
        }

        fn reader_db(&self) -> &DatabaseConnection {
            &self.db
        }
    }

    async fn build_test_db() -> DatabaseConnection {
        let db = crate::db::connection::open_test_writer(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .expect("audit query test DB should connect");
        aster_yggdrasil_migration::Migrator::run(
            &db,
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::client_secret_keys(),
        )
        .await
        .expect("audit query test migrations should succeed");
        db
    }

    /// Writes one audit row per `AuditEntityType` variant through the full
    /// manager write path, each carrying a distinct entity id.
    async fn write_one_row_per_entity_type(db: &DatabaseConnection) {
        let ctx = AuditContext::system();
        let runtime_config = RuntimeConfig::default();
        for (index, entity_type) in AuditEntityType::ALL.iter().enumerate() {
            log_with_db_and_config(
                db,
                &runtime_config,
                AuditLogInput {
                    ctx: &ctx,
                    action: AuditAction::SystemSetup,
                    entity_type: *entity_type,
                    entity_id: Some(index as i64 + 1),
                    entity_name: Some("round-trip"),
                },
                || None,
            )
            .await;
        }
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
        let db = build_test_db().await;
        let state = QueryState { db: db.clone() };
        write_one_row_per_entity_type(&db).await;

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

        db.close().await.unwrap();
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
        let db = build_test_db().await;
        let state = QueryState { db: db.clone() };
        // Simulate a legacy row whose stored entity_type predates the enum.
        aster_forge_db::create_audit_log_row(
            &db,
            aster_forge_db::AuditLogCreate {
                user_id: 0,
                action: AuditAction::SystemSetup.as_str().to_string(),
                entity_type: "ancient_unknown_entity".to_string(),
                entity_id: None,
                entity_name: Some("legacy".to_string()),
                details: None,
                ip_address: None,
                user_agent: None,
                created_at: Utc::now(),
            },
        )
        .await
        .expect("legacy wire-shaped row should insert");

        let result = query(&state, unfiltered(), 50, None).await;
        assert!(
            result.is_err(),
            "a row with an unknown stored entity_type must surface an error, not silently drop"
        );

        db.close().await.unwrap();
    }
}
