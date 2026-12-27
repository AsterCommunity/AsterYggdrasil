use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

use aster_forge_db_migration::testing::ProductMigrationStop;

use super::{AUDIT_RETENTION_KEY, INTERVAL_KEY, MAIL_RETENTION_KEY, Migration, TABLE};
use crate::Migrator;
use crate::test_support::{migrate_until, secret_keys, system_clock, test_database};

/// This migration, by name.
const MIGRATION: &str = "m20261210_000006_legacy_maintenance_settings";

async fn store(db: &DatabaseConnection, key: &str, value: &str) {
    #[expect(
        clippy::disallowed_methods,
        reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
    )]
    let delete = Query::delete()
        .from_table(Alias::new(TABLE))
        .and_where(Expr::col(Alias::new("key")).eq(key))
        .to_owned();
    db.execute(&delete).await.unwrap();
    let insert = Query::insert()
        .into_table(Alias::new(TABLE))
        .columns([
            Alias::new("key"),
            Alias::new("value"),
            Alias::new("category"),
            Alias::new("description"),
            Alias::new("updated_at"),
        ])
        .values_panic([
            key.into(),
            value.into(),
            "".into(),
            "".into(),
            aster_forge_db::clock::Clock::new(std::sync::Arc::new(
                aster_forge_utils::time::SystemClock,
            ))
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read")
            .into(),
        ])
        .to_owned();
    db.execute(&insert).await.unwrap();
}

async fn stored(db: &DatabaseConnection, key: &str) -> Option<String> {
    let select = Query::select()
        .column(Alias::new("value"))
        .from(Alias::new(TABLE))
        .and_where(Expr::col(Alias::new("key")).eq(key))
        .to_owned();
    db.query_one(&select)
        .await
        .unwrap()
        .map(|row| row.try_get_by_index(0).unwrap())
}

/// Each stored value as master read it, rewritten to what master ran: a value read back
/// unchanged is not rewritten.
#[tokio::test]
async fn stored_values_keep_what_master_ran() {
    let database = test_database("ygg_maintenance_settings").await;
    let db = database.connect().await;
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    let manager = SchemaManager::new(&db);

    for (key, before, after) in [
        (AUDIT_RETENTION_KEY, "180", "180"),
        (AUDIT_RETENTION_KEY, "1", "1"),
        (AUDIT_RETENTION_KEY, "0", "90"),
        (AUDIT_RETENTION_KEY, "-3", "90"),
        (AUDIT_RETENTION_KEY, "1.5", "90"),
        (AUDIT_RETENTION_KEY, "x", "90"),
        (AUDIT_RETENTION_KEY, "40000", "36500"),
        (AUDIT_RETENTION_KEY, " 180 ", "180"),
        // Above i64::MAX: master could not read it, so it ran 90 days.
        (AUDIT_RETENTION_KEY, "9223372036854775808", "90"),
        (INTERVAL_KEY, "30", "60"),
        (INTERVAL_KEY, "60", "60"),
        (INTERVAL_KEY, "86400", "86400"),
        (INTERVAL_KEY, "172800", "86400"),
        (INTERVAL_KEY, "0", "3600"),
        (INTERVAL_KEY, "x", "3600"),
        (INTERVAL_KEY, "-5", "3600"),
        (INTERVAL_KEY, "1.5", "3600"),
    ] {
        store(&db, key, before).await;
        Migration.up(&manager).await.unwrap();
        assert_eq!(
            stored(&db, key).await.as_deref(),
            Some(after),
            "{key} = {before}"
        );
    }

    db.close().await.unwrap();
    database.cleanup().await;
}

/// A key that is not stored stays absent: its default applies.
#[tokio::test]
async fn absent_keys_stay_absent() {
    let database = test_database("ygg_maintenance_absent").await;
    let db = database.connect().await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    assert_eq!(stored(&db, AUDIT_RETENTION_KEY).await, None);
    assert_eq!(stored(&db, INTERVAL_KEY).await, None);

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;

    assert_eq!(stored(&db, AUDIT_RETENTION_KEY).await, None);
    assert_eq!(stored(&db, INTERVAL_KEY).await, None);
    db.close().await.unwrap();
    database.cleanup().await;
}

async fn settings_count(db: &DatabaseConnection) -> i64 {
    let select = Query::select()
        .expr(Expr::col(Alias::new("id")).count())
        .from(Alias::new(TABLE))
        .to_owned();
    db.query_one(&select)
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

/// An existing installation (it has settings) without the key keeps its outbox rows forever, as
/// master did; a stored value is kept.
#[tokio::test]
async fn an_existing_installation_keeps_its_outbox_rows() {
    let database = test_database("ygg_mail_retention_existing").await;
    let db = database.connect().await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;

    store(&db, "branding_title", "Imported").await;
    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    assert_eq!(stored(&db, MAIL_RETENTION_KEY).await.as_deref(), Some("0"));

    // A rerun keeps the value an administrator stored since.
    store(&db, MAIL_RETENTION_KEY, "15").await;
    Migration.up(&SchemaManager::new(&db)).await.unwrap();
    assert_eq!(stored(&db, MAIL_RETENTION_KEY).await.as_deref(), Some("15"));

    db.close().await.unwrap();
    database.cleanup().await;
}

/// A fresh installation has no settings when the migrations run (startup seeds the defaults
/// later), so the key stays absent and its 30-day default applies.
#[tokio::test]
async fn a_fresh_installation_keeps_the_default() {
    let database = test_database("ygg_mail_retention_fresh").await;
    let db = database.connect().await;
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();

    assert_eq!(settings_count(&db).await, 0);
    assert_eq!(stored(&db, MAIL_RETENTION_KEY).await, None);

    db.close().await.unwrap();
    database.cleanup().await;
}
