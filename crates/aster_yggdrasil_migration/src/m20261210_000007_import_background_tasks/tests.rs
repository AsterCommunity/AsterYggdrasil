use aster_forge_db_migration::testing::{ProductMigrationStop, run_product_migrations_until};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::prelude::ChronoDateTimeUtc;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

use super::{CONFIG_TABLE, DAYS_KEY, HOURS_KEY, Migration};
use crate::test_support::{system_clock, test_database};
use crate::{Migrator, database_migration_lock_options, forge_migrations};

/// This migration, by name.
const IMPORT: &str = "m20261210_000007_import_background_tasks";

/// A database migrated up to, not through, this migration: the legacy task table still exists.
async fn before_import(
    prefix: &str,
) -> (aster_forge_test::database::TestDatabase, DatabaseConnection) {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    run_product_migrations_until::<Migrator>(
        &db,
        forge_migrations(),
        &database_migration_lock_options(),
        ProductMigrationStop::Before(IMPORT),
        system_clock(),
    )
    .await
    .unwrap();
    (database, db)
}

/// Runs the pending migrations up to and including this one, so the assertions see exactly what
/// this migration did, whatever the migrations after it expect of the fixtures.
async fn through_import(db: &DatabaseConnection) {
    run_product_migrations_until::<Migrator>(
        db,
        forge_migrations(),
        &database_migration_lock_options(),
        ProductMigrationStop::Through(IMPORT),
        system_clock(),
    )
    .await
    .unwrap();
}

async fn insert_user(db: &DatabaseConnection, id: i64) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    let insert = Query::insert()
        .into_table(Alias::new("users"))
        .columns(
            [
                "id",
                "public_uuid",
                "username",
                "email",
                "password_hash",
                "created_at",
                "updated_at",
            ]
            .map(Alias::new),
        )
        .values_panic([
            id.into(),
            format!("{id:032}").into(),
            format!("user{id}").into(),
            format!("user{id}@example.com").into(),
            "hash".into(),
            now.into(),
            now.into(),
        ])
        .to_owned();
    db.execute(&insert).await.unwrap();
}

/// One legacy row as Ygg's queue wrote it.
struct Legacy {
    id: i64,
    kind: &'static str,
    status: &'static str,
    creator: Option<i64>,
    attempts: i32,
    token: i64,
    lease: Option<ChronoDateTimeUtc>,
    finished: Option<ChronoDateTimeUtc>,
    can_retry: Option<bool>,
}

async fn insert_task(db: &DatabaseConnection, task: &Legacy) {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    let payload = if task.kind == "system_runtime" {
        r#"{"kind":"system_runtime","task_name":"system-health-check"}"#.to_owned()
    } else {
        format!(
            r#"{{"kind":"texture_preview_generate","texture_hash":"{}","texture_model":"default"}}"#,
            "a".repeat(64)
        )
    };
    let insert = Query::insert()
        .into_table(Alias::new("background_tasks"))
        .columns(
            [
                "id",
                "kind",
                "status",
                "creator_user_id",
                "display_name",
                "payload_json",
                "progress_current",
                "progress_total",
                "attempt_count",
                "max_attempts",
                "next_run_at",
                "processing_token",
                "lease_expires_at",
                "processing_started_at",
                "finished_at",
                "last_error",
                "failure_can_retry",
                "expires_at",
                "created_at",
                "updated_at",
            ]
            .map(Alias::new),
        )
        .values_panic([
            task.id.into(),
            task.kind.into(),
            task.status.into(),
            task.creator.into(),
            format!("task {}", task.id).into(),
            payload.into(),
            0_i64.into(),
            1_i64.into(),
            task.attempts.into(),
            3_i32.into(),
            now.into(),
            task.token.into(),
            task.lease.into(),
            task.lease.map(|_| now).into(),
            task.finished.into(),
            (task.status == "failed").then_some("render failed").into(),
            task.can_retry.into(),
            now.into(),
            now.into(),
            now.into(),
        ])
        .to_owned();
    db.execute(&insert).await.unwrap();
}

/// The imported task `id`: `(namespace, kind, status, attempts, token, subject, held lease,
/// finished, failure retry)`.
async fn imported(db: &DatabaseConnection, id: i64) -> Option<Imported> {
    let select = Query::select()
        .columns(
            [
                "namespace",
                "kind",
                "status",
                "attempt_count",
                "processing_token",
                "subject",
                "lease_expires_at",
                "finished_at",
                "failure_retry",
            ]
            .map(Alias::new),
        )
        .from(Alias::new("aster_forge_tasks"))
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .to_owned();
    let row = db.query_one(&select).await.unwrap()?;
    Some(Imported {
        namespace: row.try_get_by_index(0).unwrap(),
        kind: row.try_get_by_index(1).unwrap(),
        status: row.try_get_by_index(2).unwrap(),
        attempts: row.try_get_by_index(3).unwrap(),
        token: row.try_get_by_index(4).unwrap(),
        subject: row.try_get_by_index(5).unwrap(),
        lease: row
            .try_get_by_index::<Option<ChronoDateTimeUtc>>(6)
            .unwrap()
            .is_some(),
        finished: row
            .try_get_by_index::<Option<ChronoDateTimeUtc>>(7)
            .unwrap()
            .is_some(),
        failure_retry: row.try_get_by_index(8).unwrap(),
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Imported {
    namespace: String,
    kind: String,
    status: String,
    attempts: i32,
    token: i64,
    subject: Option<String>,
    lease: bool,
    finished: bool,
    failure_retry: Option<String>,
}

/// Every status keeps its id, status, attempts and token; a held task keeps its lease, a failed
/// one its retry decision, the creator becomes the subject; the scheduled-run history is not
/// copied; the legacy table is dropped and a rerun changes nothing.
#[tokio::test]
async fn tasks_of_every_status_are_imported_and_the_legacy_table_dropped() {
    let (database, db) = before_import("ygg_task_import").await;
    insert_user(&db, 7).await;
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .expect("the system clock should read");
    let lease = now;
    let preview = "texture_preview_generate";
    let rows = [
        Legacy {
            id: 11,
            kind: preview,
            status: "pending",
            creator: Some(7),
            attempts: 0,
            token: 0,
            lease: None,
            finished: None,
            can_retry: None,
        },
        Legacy {
            id: 12,
            kind: preview,
            status: "processing",
            creator: None,
            attempts: 1,
            token: 4,
            lease: Some(lease),
            finished: None,
            can_retry: None,
        },
        Legacy {
            id: 13,
            kind: preview,
            status: "retry",
            creator: None,
            attempts: 2,
            token: 2,
            lease: None,
            finished: None,
            can_retry: None,
        },
        Legacy {
            id: 14,
            kind: preview,
            status: "succeeded",
            creator: None,
            attempts: 0,
            token: 1,
            lease: None,
            finished: Some(now),
            can_retry: None,
        },
        Legacy {
            id: 15,
            kind: preview,
            status: "failed",
            creator: None,
            attempts: 3,
            token: 3,
            lease: None,
            finished: Some(now),
            can_retry: Some(true),
        },
        Legacy {
            id: 16,
            kind: preview,
            status: "failed",
            creator: None,
            attempts: 1,
            token: 1,
            lease: None,
            finished: None,
            can_retry: Some(false),
        },
        Legacy {
            id: 17,
            kind: preview,
            status: "canceled",
            creator: None,
            attempts: 0,
            token: 0,
            lease: None,
            finished: Some(now),
            can_retry: None,
        },
        Legacy {
            id: 18,
            kind: "system_runtime",
            status: "succeeded",
            creator: None,
            attempts: 0,
            token: 1,
            lease: None,
            finished: Some(now),
            can_retry: None,
        },
    ];
    for row in &rows {
        insert_task(&db, row).await;
    }

    through_import(&db).await;

    let manager = SchemaManager::new(&db);
    assert!(!manager.has_table("background_tasks").await.unwrap());
    let ygg = "com.astercosm.yggdrasil".to_owned();
    let expect = |status: &str,
                  attempts,
                  token,
                  subject: Option<&str>,
                  lease,
                  finished,
                  retry: Option<&str>| Imported {
        namespace: ygg.clone(),
        kind: preview.to_owned(),
        status: status.to_owned(),
        attempts,
        token,
        subject: subject.map(str::to_owned),
        lease,
        finished,
        failure_retry: retry.map(str::to_owned),
    };
    assert_eq!(
        imported(&db, 11).await,
        Some(expect("pending", 0, 0, Some("user:7"), false, false, None))
    );
    assert_eq!(
        imported(&db, 12).await,
        Some(expect("processing", 1, 4, None, true, false, None))
    );
    assert_eq!(
        imported(&db, 13).await,
        Some(expect("retry", 2, 2, None, false, false, None))
    );
    assert_eq!(
        imported(&db, 14).await,
        Some(expect("succeeded", 0, 1, None, false, true, None))
    );
    assert_eq!(
        imported(&db, 15).await,
        Some(expect("failed", 3, 3, None, false, true, Some("manual")))
    );
    // A finished task without a finish time finishes at its last update.
    assert_eq!(
        imported(&db, 16).await,
        Some(expect("failed", 1, 1, None, false, true, Some("never")))
    );
    assert_eq!(
        imported(&db, 17).await,
        Some(expect("canceled", 0, 0, None, false, true, None))
    );
    assert_eq!(
        imported(&db, 18).await,
        None,
        "the scheduled-run history is not copied"
    );

    // A rerun finds no legacy table and changes nothing.
    Migration.up(&manager).await.unwrap();
    assert_eq!(
        imported(&db, 11).await.map(|task| task.status),
        Some("pending".to_owned())
    );

    db.close().await.unwrap();
    database.cleanup().await;
}

/// A fresh installation has an empty legacy table: the import copies nothing and drops it.
#[tokio::test]
async fn a_fresh_installation_imports_nothing() {
    let database = test_database("ygg_task_import_fresh").await;
    let db = database.connect().await;
    through_import(&db).await;
    let manager = SchemaManager::new(&db);
    assert!(!manager.has_table("background_tasks").await.unwrap());
    assert!(manager.has_table("aster_forge_tasks").await.unwrap());
    db.close().await.unwrap();
    database.cleanup().await;
}

/// Stores `value` under `key` as the only retention key.
async fn store(db: &DatabaseConnection, key: &str, value: &str) {
    let delete = Query::delete()
        .from_table(Alias::new(CONFIG_TABLE))
        .and_where(Expr::col(Alias::new("key")).is_in([HOURS_KEY, DAYS_KEY]))
        .to_owned();
    db.execute(&delete).await.unwrap();
    insert(db, key, value).await;
}

async fn insert(db: &DatabaseConnection, key: &str, value: &str) {
    let insert = Query::insert()
        .into_table(Alias::new(CONFIG_TABLE))
        .columns(["key", "value", "category", "description", "updated_at"].map(Alias::new))
        .values_panic([
            key.into(),
            value.into(),
            "".into(),
            "".into(),
            Expr::current_timestamp(),
        ])
        .to_owned();
    db.execute(&insert).await.unwrap();
}

async fn stored(db: &DatabaseConnection, key: &str) -> Option<String> {
    super::stored(db, key).await.unwrap()
}

/// Each stored hour value becomes the days master's reading of it gives, and the old key goes.
#[tokio::test]
async fn retention_hours_become_days() {
    let database = test_database("ygg_task_retention").await;
    let db = database.connect().await;
    through_import(&db).await;
    let manager = SchemaManager::new(&db);

    for (hours, days) in [
        ("1", "1"),
        ("24", "1"),
        ("25", "2"),
        ("0", "1"),
        ("-3", "1"),
        ("x", "1"),
    ] {
        store(&db, HOURS_KEY, hours).await;
        Migration.up(&manager).await.unwrap();
        assert_eq!(
            stored(&db, DAYS_KEY).await.as_deref(),
            Some(days),
            "{hours} hours"
        );
        assert_eq!(
            stored(&db, HOURS_KEY).await,
            None,
            "{hours} hours: the old key is deleted"
        );
    }

    db.close().await.unwrap();
    database.cleanup().await;
}

/// With both keys stored, the day value is kept as it is and the hours are deleted.
#[tokio::test]
async fn a_stored_day_retention_wins_over_the_hours() {
    let database = test_database("ygg_task_retention_both").await;
    let db = database.connect().await;
    through_import(&db).await;
    store(&db, DAYS_KEY, "7").await;
    insert(&db, HOURS_KEY, "25").await;

    Migration.up(&SchemaManager::new(&db)).await.unwrap();

    assert_eq!(stored(&db, DAYS_KEY).await.as_deref(), Some("7"));
    assert_eq!(stored(&db, HOURS_KEY).await, None);
    db.close().await.unwrap();
    database.cleanup().await;
}

/// Without a stored value nothing is written: the 1-day default applies.
#[tokio::test]
async fn an_absent_retention_stays_absent() {
    let database = test_database("ygg_task_retention_absent").await;
    let db = database.connect().await;
    through_import(&db).await;
    assert_eq!(stored(&db, HOURS_KEY).await, None);

    Migration.up(&SchemaManager::new(&db)).await.unwrap();

    assert_eq!(stored(&db, HOURS_KEY).await, None);
    assert_eq!(stored(&db, DAYS_KEY).await, None);
    db.close().await.unwrap();
    database.cleanup().await;
}

#[test]
fn hours_convert_as_master_read_them() {
    for (hours, days) in [
        ("1", 1),
        ("24", 1),
        ("25", 2),
        ("48", 2),
        ("87600", 3650),
        ("9223372036854775807", 36_500),
        ("0", 1),
        ("-3", 1),
        ("x", 1),
        ("1.5", 1),
        (" 25", 1),
        ("", 1),
    ] {
        assert_eq!(super::retention_days(hours), days, "{hours:?}");
    }
}
