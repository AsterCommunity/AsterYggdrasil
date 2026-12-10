use aster_forge_db_migration::testing::assert_byte_exact_keys;
use sea_orm_migration::sea_orm::{ConnectionTrait, DbBackend, Statement};

use crate::Migrator;
use crate::test_support::{system_clock, test_database};

/// Key columns of tables a later adoption step imports into Forge (and
/// drops) or canonicalizes; each step removes its entries, and the assertion
/// fails on an entry that went stale.
const PENDING_ELSEWHERE: &[(&str, &str)] = &[
    ("auth_sessions", "id"),
    ("auth_sessions", "current_refresh_jti"),
    ("contact_verification_tokens", "token_hash"),
    ("contact_verification_tokens", "channel"),
    ("contact_verification_tokens", "purpose"),
    ("external_auth_email_verification_flows", "flow_token_hash"),
    ("external_auth_identities", "identity_namespace"),
    ("external_auth_identities", "subject"),
    ("external_auth_login_flows", "state_hash"),
    ("external_auth_providers", "provider_kind"),
    ("external_auth_providers", "key"),
    ("minecraft_profiles", "name"),
    ("passkeys", "credential_id"),
    ("runtime_leases", "lease_id"),
    ("scheduled_tasks", "task_id"),
    ("scheduled_tasks", "namespace"),
    ("scheduled_tasks", "task_name"),
    ("system_config", "key"),
    ("users", "public_uuid"),
    ("users", "username"),
    ("users", "email"),
    ("users", "pending_email"),
];

/// Every listed table and column exists on every backend, and on MySQL each
/// one ends byte-exact, the unique and primary keys included.
#[tokio::test]
async fn identifier_columns_are_byte_exact_after_the_upgrade() {
    let database = test_database("ygg_byte_exact").await;
    let db = database.connect().await;
    Migrator::run(&db, system_clock()).await.unwrap();

    assert_byte_exact_keys(&db, PENDING_ELSEWHERE).await;
    if db.get_database_backend() == DbBackend::MySql {
        for (table, column) in [
            ("minecraft_texture_blobs", "hash"),
            ("minecraft_texture_blobs", "storage_key"),
            ("yggdrasil_tokens", "client_token"),
        ] {
            let row = db
                .query_one_raw(Statement::from_sql_and_values(
                    DbBackend::MySql,
                    "SELECT COLLATION_NAME FROM information_schema.COLUMNS \
                     WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? AND COLUMN_NAME = ?",
                    [table.into(), column.into()],
                ))
                .await
                .unwrap()
                .unwrap();
            let collation: String = row.try_get_by_index(0).unwrap();
            assert_eq!(collation, "utf8mb4_0900_bin", "{table}.{column}");
        }
    }

    // A second run finds nothing to change.
    super::byte_exact_columns()
        .prepare(&sea_orm_migration::SchemaManager::new(&db))
        .await
        .unwrap()
        .apply(&sea_orm_migration::SchemaManager::new(&db))
        .await
        .unwrap();

    db.close().await.unwrap();
    database.cleanup().await;
}
