use sea_orm_migration::sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};

use aster_forge_db_migration::test_support::{ProductMigrationStop, run_product_migrations_until};

use crate::Migrator;
use crate::coordination::{database_migration_lock_options, forge_migrations};
use crate::test_support::system_clock;

const MIGRATION: &str = "m20261208_000006_end_integer_subject_sessions";

/// A database migrated up to this migration, Forge's tables and the imports before it included.
async fn database_before_migration() -> DatabaseConnection {
    let mut options = ConnectOptions::new("sqlite::memory:");
    options.max_connections(1).min_connections(1);
    let db = Database::connect(options).await.unwrap();
    run_product_migrations_until::<Migrator>(
        &db,
        forge_migrations(),
        &database_migration_lock_options(),
        ProductMigrationStop::Before(MIGRATION),
        system_clock(),
    )
    .await
    .unwrap();
    db
}

async fn insert_user(db: &DatabaseConnection, id: i64, public_uuid: &str) {
    db.execute_raw(Statement::from_string(
        DbBackend::Sqlite,
        format!(
            "INSERT INTO users (id, public_uuid, username, email, password_hash, role, status, \
             session_version, created_at, updated_at, must_change_password) VALUES ({id}, \
             '{public_uuid}', 'user{id}', 'user{id}@example.com', 'hash', 'user', 'active', 1, \
             '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z', 0)"
        ),
    ))
    .await
    .unwrap();
}

async fn insert_session(db: &DatabaseConnection, user_id: i64) {
    db.execute_raw(Statement::from_string(
        DbBackend::Sqlite,
        format!(
            "INSERT INTO auth_sessions (id, user_id, current_refresh_jti, refresh_expires_at, \
             created_at, last_seen_at) VALUES ('session-{user_id}', {user_id}, \
             'jti-{user_id}', '2027-01-01T00:00:00Z', '2026-12-01T00:00:00Z', \
             '2026-12-01T00:00:00Z')"
        ),
    ))
    .await
    .unwrap();
}

async fn count(db: &DatabaseConnection, table: &str) -> i64 {
    db.query_one_raw(Statement::from_string(
        DbBackend::Sqlite,
        format!("SELECT COUNT(*) FROM {table}"),
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get_by_index(0)
    .unwrap()
}

#[tokio::test]
async fn canonical_public_ids_pass_and_every_session_ends() {
    let db = database_before_migration().await;
    insert_user(&db, 1, &uuid::Uuid::new_v4().simple().to_string()).await;
    insert_user(&db, 2, &uuid::Uuid::new_v4().simple().to_string()).await;
    insert_session(&db, 1).await;
    insert_session(&db, 2).await;

    Migrator::run(&db, system_clock()).await.unwrap();

    assert_eq!(count(&db, "auth_sessions").await, 0);
    assert_eq!(count(&db, "users").await, 2);
}
