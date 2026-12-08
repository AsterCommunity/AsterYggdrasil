use sea_orm_migration::sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};

use super::is_canonical_v4;
use crate::test_support::system_clock;
use crate::{Migrator, MigratorTrait};

const MIGRATION: &str = "m20261207_000001_require_canonical_public_ids";

/// A database migrated up to this migration: the old release's schema, where the Forge
/// imports that follow it have not run.
#[expect(
    clippy::disallowed_methods,
    reason = "seeds the pre-upgrade schema by applying only the migrations before this one"
)]
async fn database_before_migration() -> DatabaseConnection {
    let mut options = ConnectOptions::new("sqlite::memory:");
    options.max_connections(1).min_connections(1);
    let db = Database::connect(options).await.unwrap();
    let before = Migrator::migrations()
        .iter()
        .position(|migration| migration.name() == MIGRATION)
        .unwrap();
    Migrator::up(&db, Some(u32::try_from(before).unwrap()))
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

#[test]
fn only_lowercase_simple_v4_is_canonical() {
    let v4 = uuid::Uuid::new_v4();
    assert!(is_canonical_v4(&v4.simple().to_string()));
    assert!(!is_canonical_v4(&v4.hyphenated().to_string()));
    assert!(!is_canonical_v4(&v4.simple().to_string().to_uppercase()));
    assert!(!is_canonical_v4(&uuid::Uuid::nil().simple().to_string()));
    assert!(!is_canonical_v4(
        &uuid::Uuid::from_u128(0x1234_5678_1234_1234_8234_1234_5678_9abc)
            .simple()
            .to_string()
    ));
    assert!(!is_canonical_v4("not-a-uuid"));
}

#[tokio::test]
async fn canonical_public_ids_let_the_upgrade_continue() {
    let db = database_before_migration().await;
    insert_user(&db, 1, &uuid::Uuid::new_v4().simple().to_string()).await;
    insert_session(&db, 1).await;

    Migrator::run(&db, system_clock()).await.unwrap();

    assert_eq!(count(&db, "users").await, 1);
    assert_eq!(count(&db, "auth_sessions").await, 0);
}

#[tokio::test]
async fn a_non_canonical_public_id_stops_the_upgrade_before_the_forge_imports() {
    let db = database_before_migration().await;
    insert_user(&db, 1, &uuid::Uuid::new_v4().simple().to_string()).await;
    let hyphenated = uuid::Uuid::new_v4().hyphenated().to_string();
    insert_user(&db, 7, &hyphenated[..32]).await;
    insert_session(&db, 1).await;

    let error = Migrator::run(&db, system_clock())
        .await
        .unwrap_err()
        .operator_detail()
        .to_string();

    assert!(error.contains("user ids: 7"), "{error}");
    assert!(error.contains("UUID v4"), "{error}");
    // Nothing of the Forge adoption ran: the legacy tables and the sessions are untouched.
    assert_eq!(count(&db, "runtime_leases").await, 0);
    assert_eq!(count(&db, "system_config").await, 0);
    assert_eq!(count(&db, "auth_sessions").await, 1);
    assert_eq!(
        count(
            &db,
            "seaql_migrations WHERE version LIKE 'm20261208%' OR version = 'm20261207_000001_require_canonical_public_ids'"
        )
        .await,
        0
    );
}
