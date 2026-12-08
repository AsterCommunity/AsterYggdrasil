//! Audit log repository: the product's typed view over Forge's audit store.

use aster_forge_api::SortOrder;
use aster_forge_audit::{
    AuditLogCursor, AuditLogFilter, AuditLogOrder, AuditLogQueryError, AuditLogSortValue,
    AuditLogStore,
};
use chrono::{DateTime, Utc};

use crate::errors::{AsterError, Result};
use aster_forge_api::CursorSlice;
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};
use aster_yggdrasil_model::types::audit_log::AuditLogRecord;

/// Filters for paginated admin audit log queries; all filters combine with AND.
pub struct AuditLogQuery<'a> {
    /// Restricts results to entries created by this user id when set.
    pub user_id: Option<i64>,
    /// Restricts results to this action's wire string when set.
    pub action: Option<&'a str>,
    /// Restricts results to entries targeting this entity type when set.
    pub entity_type: Option<AuditEntityType>,
    /// Restricts results to entries targeting this entity id when set.
    pub entity_id: Option<i64>,
    /// Restricts results to entries created at or after this instant when set.
    pub after: Option<DateTime<Utc>>,
    /// Restricts results to entries created at or before this instant when set.
    pub before: Option<DateTime<Utc>>,
    /// Page size; clamped to 1..=200 entries.
    pub limit: u64,
    /// `(created_at, id)` cursor of the previous page's last item.
    pub cursor: Option<(DateTime<Utc>, i64)>,
}

/// Paginates audit log entries using a keyset cursor over `(created_at, id)`, newest first.
///
/// The returned [`CursorSlice`] carries the filtered total count and a next cursor, which is
/// absent on the last page.
pub async fn find_with_filters_cursor(
    store: &AuditLogStore,
    query: AuditLogQuery<'_>,
) -> Result<CursorSlice<AuditLogRecord>> {
    let limit = query.limit.clamp(1, 200);
    // The product lists newest first: the default order, `(created_at, id)` descending.
    let cursor = query.cursor.map(|(created_at, id)| AuditLogCursor {
        direction: SortOrder::Desc,
        value: AuditLogSortValue::CreatedAt(created_at),
        id,
    });
    let page = store
        .find_with_filters_cursor(aster_forge_audit::AuditLogQuery {
            filter: AuditLogFilter {
                user_id: query.user_id,
                action: query.action,
                entity_type: query.entity_type.map(|entity_type| entity_type.as_str()),
                entity_id: query.entity_id,
                after: query.after,
                before: query.before,
            },
            order: AuditLogOrder::default(),
            limit,
            cursor: cursor.as_ref(),
        })
        .await
        .map_err(|error| match error {
            // The product only builds newest-first cursors, so a mismatch is a product bug.
            AuditLogQueryError::CursorOrderMismatch { .. } => {
                AsterError::internal_error(error.to_string())
            }
            AuditLogQueryError::Database(error) => AsterError::from(error),
        })?;
    let has_more = page.has_more();

    Ok(CursorSlice {
        items: page
            .items
            .into_iter()
            .map(|entry| {
                AuditLogRecord::try_from(entry)
                    .map_err(|error| AsterError::database_operation(error.to_string()))
            })
            .collect::<Result<Vec<_>>>()?,
        total: page.total,
        has_more,
    })
}

/// Counts audit entries created in `[start, end)` restricted to the given actions.
///
/// Returns 0 when `actions` is empty.
pub async fn count_created_between_with_actions(
    store: &AuditLogStore,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    actions: &[AuditAction],
) -> Result<u64> {
    let actions = action_wire_values(actions);
    Ok(store
        .count_created_between_with_actions(start, end, &actions)
        .await?)
}

/// Counts distinct acting users behind audit entries created in `[start, end)` for the given
/// actions.
///
/// Returns 0 when `actions` is empty.
pub async fn count_distinct_users_created_between_with_actions(
    store: &AuditLogStore,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    actions: &[AuditAction],
) -> Result<u64> {
    let actions = action_wire_values(actions);
    Ok(store
        .count_distinct_users_created_between_with_actions(start, end, &actions)
        .await?)
}

fn action_wire_values(actions: &[AuditAction]) -> Vec<&str> {
    actions.iter().map(|action| action.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use aster_forge_audit::{AuditLogCreate, AuditLogEntry, AuditLogStore};
    use aster_forge_utils::idempotency_key::IdempotencyKey;
    use aster_forge_utils::time::ManualClock;
    use chrono::{DateTime, Duration, Utc};

    use super::{
        AuditLogQuery, count_distinct_users_created_between_with_actions, find_with_filters_cursor,
    };
    use crate::runtime::test_support::{TestDatabase, memory_database_with_clock};
    use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};
    use aster_yggdrasil_model::types::audit_log::AuditLogRecord;

    /// A whole-second time every backend stores exactly.
    fn base() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    /// A database whose stores read `clock`: the audit store dates each entry by the time the
    /// test set on it.
    async fn build_test_db(clock: &ManualClock) -> TestDatabase {
        memory_database_with_clock(Arc::new(clock.clone())).await
    }

    /// Records one entry atomically, as an audited write would, with the store's clock at `at`.
    async fn create(
        test_db: &TestDatabase,
        clock: &ManualClock,
        at: DateTime<Utc>,
        request: AuditLogCreate,
    ) -> AuditLogEntry {
        clock.set(at);
        let store = &test_db.stores.audit_logs;
        aster_forge_db::transaction::with_transaction(&test_db.db, async |txn| {
            store.create_in(txn, request).await
        })
        .await
        .unwrap()
        .into_entry()
    }

    fn audit_request(
        user_id: i64,
        action: AuditAction,
        entity_type: AuditEntityType,
        entity_id: Option<i64>,
        entity_name: &str,
        ip_address: &str,
    ) -> AuditLogCreate {
        AuditLogCreate {
            idempotency_key: IdempotencyKey::parse(&format!("test:{}", uuid::Uuid::new_v4()))
                .unwrap(),
            user_id,
            action: action.as_str().to_string(),
            entity_type: entity_type.as_str().to_string(),
            entity_id,
            entity_name: Some(entity_name.to_string()),
            details: Some(
                serde_json::json!({
                    "entity_name": entity_name,
                    "action": action.as_str(),
                })
                .to_string(),
            ),
            ip_address: Some(ip_address.to_string()),
            user_agent: Some("audit-repo-test".to_string()),
        }
    }

    async fn all_audit_count(store: &AuditLogStore) -> u64 {
        find_with_filters_cursor(store, everything(1))
            .await
            .unwrap()
            .total
    }

    fn everything(limit: u64) -> AuditLogQuery<'static> {
        AuditLogQuery {
            user_id: None,
            action: None,
            entity_type: None,
            entity_id: None,
            after: None,
            before: None,
            limit,
            cursor: None,
        }
    }

    fn ids(entries: Vec<AuditLogRecord>) -> Vec<i64> {
        entries.into_iter().map(|item| item.id).collect()
    }

    #[tokio::test]
    async fn forge_create_requests_are_visible_through_product_query_facade() {
        let clock = ManualClock::new(base());
        let test_db = build_test_db(&clock).await;
        let store = &test_db.stores.audit_logs;
        store.create_many(Vec::new()).await.unwrap();
        assert_eq!(all_audit_count(store).await, 0);

        let entry = create(
            &test_db,
            &clock,
            base(),
            audit_request(
                42,
                AuditAction::UserLogin,
                AuditEntityType::AuthSession,
                Some(7),
                "admin",
                "127.0.0.1",
            ),
        )
        .await;

        assert!(entry.id > 0);
        assert_eq!(entry.user_id, 42);
        assert_eq!(entry.action, AuditAction::UserLogin.as_str());
        assert_eq!(entry.entity_type, AuditEntityType::AuthSession.as_str());
        assert_eq!(entry.entity_id, Some(7));
        assert_eq!(entry.entity_name.as_deref(), Some("admin"));
        assert_eq!(entry.ip_address.as_deref(), Some("127.0.0.1"));
        assert_eq!(
            entry.created_at,
            base(),
            "the store dates the row by its clock"
        );
        assert_eq!(all_audit_count(store).await, 1);

        test_db.db.close().await.unwrap();
    }

    #[tokio::test]
    async fn count_distinct_users_created_between_with_actions_excludes_duplicates_and_system_user()
    {
        let clock = ManualClock::new(base());
        let test_db = build_test_db(&clock).await;
        let store = &test_db.stores.audit_logs;
        let seeded = [
            (
                10,
                AuditAction::UserLogin,
                AuditEntityType::AuthSession,
                1,
                "login-1",
                "192.0.2.10",
            ),
            (
                10,
                AuditAction::UserRefreshToken,
                AuditEntityType::AuthSession,
                2,
                "refresh-duplicate",
                "192.0.2.10",
            ),
            (
                20,
                AuditAction::MinecraftTextureUpload,
                AuditEntityType::MinecraftTexture,
                3,
                "texture",
                "192.0.2.20",
            ),
            (
                0,
                AuditAction::UserLogin,
                AuditEntityType::AuthSession,
                4,
                "system-context",
                "192.0.2.30",
            ),
            (
                30,
                AuditAction::ConfigUpdate,
                AuditEntityType::SystemConfig,
                5,
                "config",
                "192.0.2.40",
            ),
        ];
        for (offset, (user_id, action, entity_type, entity_id, name, ip)) in (0_i64..).zip(seeded) {
            create(
                &test_db,
                &clock,
                base() + Duration::seconds(offset),
                audit_request(user_id, action, entity_type, Some(entity_id), name, ip),
            )
            .await;
        }

        let count = count_distinct_users_created_between_with_actions(
            store,
            base() - Duration::seconds(1),
            base() + Duration::seconds(10),
            &[
                AuditAction::UserLogin,
                AuditAction::UserRefreshToken,
                AuditAction::MinecraftTextureUpload,
            ],
        )
        .await
        .unwrap();

        assert_eq!(count, 2);
        test_db.db.close().await.unwrap();
    }

    #[tokio::test]
    async fn find_with_filters_applies_all_supported_predicates() {
        let clock = ManualClock::new(base());
        let test_db = build_test_db(&clock).await;
        let store = &test_db.stores.audit_logs;
        let ignored_by_action = create(
            &test_db,
            &clock,
            base() - Duration::seconds(30),
            audit_request(
                10,
                AuditAction::UserLogin,
                AuditEntityType::AuthSession,
                Some(1),
                "login",
                "192.0.2.10",
            ),
        )
        .await;
        let expected = create(
            &test_db,
            &clock,
            base() - Duration::seconds(20),
            audit_request(
                10,
                AuditAction::ConfigUpdate,
                AuditEntityType::SystemConfig,
                Some(2),
                "branding_title",
                "192.0.2.11",
            ),
        )
        .await;
        let ignored_by_user = create(
            &test_db,
            &clock,
            base() - Duration::seconds(20),
            audit_request(
                20,
                AuditAction::ConfigUpdate,
                AuditEntityType::SystemConfig,
                Some(2),
                "branding_title",
                "192.0.2.12",
            ),
        )
        .await;
        let ignored_by_time = create(
            &test_db,
            &clock,
            base() - Duration::seconds(5),
            audit_request(
                10,
                AuditAction::ConfigUpdate,
                AuditEntityType::SystemConfig,
                Some(2),
                "late",
                "192.0.2.13",
            ),
        )
        .await;

        let page = find_with_filters_cursor(
            store,
            AuditLogQuery {
                user_id: Some(10),
                action: Some(AuditAction::ConfigUpdate.as_str()),
                entity_type: Some(AuditEntityType::SystemConfig),
                entity_id: Some(2),
                after: Some(base() - Duration::seconds(25)),
                before: Some(base() - Duration::seconds(15)),
                limit: 10,
                cursor: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(page.total, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, expected.id);
        assert_ne!(page.items[0].id, ignored_by_action.id);
        assert_ne!(page.items[0].id, ignored_by_user.id);
        assert_ne!(page.items[0].id, ignored_by_time.id);

        test_db.db.close().await.unwrap();
    }

    #[tokio::test]
    async fn find_with_filters_pages_by_created_at_cursor() {
        let clock = ManualClock::new(base());
        let test_db = build_test_db(&clock).await;
        let store = &test_db.stores.audit_logs;
        let first = create(
            &test_db,
            &clock,
            base() + Duration::seconds(30),
            audit_request(
                20,
                AuditAction::UserLogout,
                AuditEntityType::User,
                Some(20),
                "gamma",
                "192.0.2.3",
            ),
        )
        .await;
        let second = create(
            &test_db,
            &clock,
            base() + Duration::seconds(10),
            audit_request(
                10,
                AuditAction::ConfigUpdate,
                AuditEntityType::SystemConfig,
                Some(10),
                "alpha",
                "192.0.2.1",
            ),
        )
        .await;
        let third = create(
            &test_db,
            &clock,
            base() + Duration::seconds(20),
            audit_request(
                30,
                AuditAction::AdminCleanupTasks,
                AuditEntityType::Task,
                Some(30),
                "beta",
                "192.0.2.2",
            ),
        )
        .await;

        let first_page = find_with_filters_cursor(store, everything(2))
            .await
            .unwrap();
        assert_eq!(first_page.total, 3);
        assert!(first_page.has_more);
        let last = first_page.items.last().unwrap();
        let cursor = Some((last.created_at, last.id));
        assert_eq!(ids(first_page.items), vec![first.id, third.id]);

        let second_page = find_with_filters_cursor(
            store,
            AuditLogQuery {
                cursor,
                ..everything(2)
            },
        )
        .await
        .unwrap();
        assert!(!second_page.has_more);
        assert_eq!(ids(second_page.items), vec![second.id]);

        test_db.db.close().await.unwrap();
    }

    #[tokio::test]
    async fn delete_expired_keeps_the_retention_boundary_and_cursor_list_orders_recent_entries() {
        let retention = std::time::Duration::from_secs(60);
        let cutoff = base() - Duration::seconds(60);
        let clock = ManualClock::new(base());
        let test_db = build_test_db(&clock).await;
        let store = &test_db.stores.audit_logs;
        let old = create(
            &test_db,
            &clock,
            cutoff - Duration::seconds(1),
            audit_request(
                1,
                AuditAction::ServerStart,
                AuditEntityType::System,
                None,
                "old",
                "192.0.2.1",
            ),
        )
        .await;
        let at_cutoff = create(
            &test_db,
            &clock,
            cutoff,
            audit_request(
                1,
                AuditAction::ServerShutdown,
                AuditEntityType::System,
                None,
                "cutoff",
                "192.0.2.2",
            ),
        )
        .await;
        let recent = create(
            &test_db,
            &clock,
            cutoff + Duration::seconds(1),
            audit_request(
                1,
                AuditAction::ConfigDelete,
                AuditEntityType::SystemConfig,
                Some(3),
                "recent",
                "192.0.2.3",
            ),
        )
        .await;

        let page = find_with_filters_cursor(store, everything(2))
            .await
            .unwrap();
        assert_eq!(page.total, 3);
        assert!(page.has_more);
        assert_eq!(ids(page.items), vec![recent.id, at_cutoff.id]);

        // The store deletes what was created before its own reading minus the retention.
        clock.set(base());
        assert_eq!(store.delete_expired(retention).await.unwrap(), 1);
        let remaining = find_with_filters_cursor(store, everything(10))
            .await
            .unwrap();
        assert_eq!(remaining.total, 2);
        assert!(remaining.items.iter().all(|item| item.id != old.id));
        assert_eq!(ids(remaining.items), vec![recent.id, at_cutoff.id]);

        test_db.db.close().await.unwrap();
    }
}
