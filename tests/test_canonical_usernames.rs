//! `m20261209_000001_canonical_usernames` on SQLite, PostgreSQL and MySQL:
//! stored usernames are lowercased, colliding usernames refuse the upgrade
//! without changing anything, and MySQL compares the column byte for byte.

#[macro_use]
mod common;

use aster_yggdrasil_migration::Migrator;
use aster_forge_db::ExecuteSql;
use aster_forge_utils::time::{Clock, SystemClock};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};

const MIGRATION: &str = "m20261209_000001_canonical_usernames";

async fn connect(database_url: &str, backend: DbBackend) -> DatabaseConnection {
    match backend {
        DbBackend::Sqlite => aster_yggdrasil::db::open_database(
            &aster_forge_db::DatabaseConfig {
                url: database_url.to_owned().into(),
                pool_size: 1,
                retry_count: 0,
            },
            &aster_forge_metrics::NoopMetrics::arc(),
        )
        .await
        .expect("database should connect")
        .writer()
        .clone(),
        _ => sea_orm::Database::connect(database_url)
            .await
            .expect("database should connect"),
    }
}

/// Migrates everything, then takes the canonical-username migration back out of the ledger
/// (and, on MySQL, gives `users.username` its earlier case-folding collation), so the next run
/// applies it to the rows a test inserts.
async fn migrate_to_before(db: &DatabaseConnection, backend: DbBackend) {
    Migrator::run(db).await.expect("migrations should apply");
    db.execute_sql(&format!(
        "DELETE FROM seaql_migrations WHERE version = '{MIGRATION}'"
    ))
    .await
    .unwrap();
    if backend == DbBackend::MySql {
        db.execute_sql(
            "ALTER TABLE users MODIFY username varchar(128) \
             CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci NOT NULL",
        )
        .await
        .unwrap();
    }
}

async fn insert_user(db: &DatabaseConnection, backend: DbBackend, index: u32, username: &str) {
    let sql = match backend {
        DbBackend::Postgres => {
            "INSERT INTO users (public_uuid, username, email, password_hash, role, status, \
             session_version, created_at, updated_at) \
             VALUES ($1, $2, $3, 'hash', 'user', 'active', 1, $4, $5)"
        }
        _ => {
            "INSERT INTO users (public_uuid, username, email, password_hash, role, status, \
             session_version, created_at, updated_at) \
             VALUES (?, ?, ?, 'hash', 'user', 'active', 1, ?, ?)"
        }
    };
    let now = SystemClock.now();
    db.execute_raw(Statement::from_sql_and_values(
        backend,
        sql,
        [
            format!("{index:032x}").into(),
            username.into(),
            format!("user{index}@example.com").into(),
            now.into(),
            now.into(),
        ],
    ))
    .await
    .expect("user row should insert");
}

async fn usernames(db: &DatabaseConnection, backend: DbBackend) -> Vec<String> {
    db.query_all_raw(Statement::from_string(
        backend,
        "SELECT username FROM users ORDER BY id",
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| row.try_get::<String>("", "username").unwrap())
    .collect()
}

async fn applied(db: &DatabaseConnection, backend: DbBackend) -> bool {
    !db.query_all_raw(Statement::from_string(
        backend,
        format!("SELECT version FROM seaql_migrations WHERE version = '{MIGRATION}'"),
    ))
    .await
    .unwrap()
    .is_empty()
}

async fn exercise_lowercasing(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_to_before(&db, backend).await;
    insert_user(&db, backend, 1, "Alice-01").await;
    insert_user(&db, backend, 2, "bob_02").await;
    insert_user(&db, backend, 3, "CAROL").await;

    Migrator::run(&db)
        .await
        .expect("the migration should apply");

    assert_eq!(
        usernames(&db, backend).await,
        ["alice-01", "bob_02", "carol"]
    );
    if backend == DbBackend::MySql {
        let row = db
            .query_one_raw(Statement::from_string(
                backend,
                "SELECT COLLATION_NAME AS collation_name FROM information_schema.COLUMNS \
                 WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'users' \
                 AND COLUMN_NAME = 'username'",
            ))
            .await
            .unwrap()
            .unwrap();
        let collation: String = row.try_get("", "collation_name").unwrap();
        assert_eq!(collation, "utf8mb4_0900_bin");
    }
    // The unique index still holds, byte for byte.
    let duplicate = db
        .execute_raw(Statement::from_string(
            backend,
            "UPDATE users SET username = 'alice-01' WHERE username = 'carol'",
        ))
        .await;
    assert!(duplicate.is_err(), "usernames stay unique");
    db.close().await.unwrap();
}

/// Usernames differing only in case can only exist where the old column
/// compared case-sensitively (SQLite and PostgreSQL); MySQL's case-folding
/// unique index never allowed them.
async fn exercise_collision_refusal(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_to_before(&db, backend).await;
    insert_user(&db, backend, 1, "Alice").await;
    insert_user(&db, backend, 2, "alice").await;
    insert_user(&db, backend, 3, "Bob-1").await;

    let error = Migrator::run(&db)
        .await
        .err()
        .expect("colliding usernames must refuse the migration");
    let message = error.operator_detail().to_string();
    assert!(message.contains("alice (2 accounts)"), "{message}");
    assert!(message.contains("Rename all but one"), "{message}");
    assert!(!message.contains("bob-1"), "{message}");
    assert_eq!(usernames(&db, backend).await, ["Alice", "alice", "Bob-1"]);
    assert!(!applied(&db, backend).await);

    // Once the operator renames one of them, the upgrade goes through.
    db.execute_sql("UPDATE users SET username = 'alice2' WHERE username = 'alice'")
        .await
        .unwrap();
    Migrator::run(&db)
        .await
        .expect("the migration should apply");
    assert_eq!(usernames(&db, backend).await, ["alice", "alice2", "bob-1"]);
    db.close().await.unwrap();
}

fn sqlite_url(label: &str) -> (String, String) {
    let path = format!(
        "/tmp/asteryggdrasil-canonical-usernames-{label}-{}.db",
        uuid::Uuid::new_v4()
    );
    (format!("sqlite://{path}?mode=rwc"), path)
}

#[actix_web::test]
async fn sqlite_usernames_are_lowercased() {
    let (url, path) = sqlite_url("lower");
    exercise_lowercasing(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn sqlite_colliding_usernames_refuse_the_upgrade() {
    let (url, path) = sqlite_url("collide");
    exercise_collision_refusal(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_usernames_are_lowercased() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_lowercasing(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn postgres_colliding_usernames_refuse_the_upgrade() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_collision_refusal(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn mysql_usernames_are_lowercased_and_compared_byte_for_byte() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_lowercasing(&url, DbBackend::MySql).await;
}
