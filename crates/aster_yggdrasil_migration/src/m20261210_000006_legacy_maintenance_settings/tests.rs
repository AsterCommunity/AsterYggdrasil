use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

use super::{AUDIT_RETENTION_KEY, INTERVAL_KEY, Migration, TABLE};
use crate::Migrator;
use crate::test_support::{system_clock, test_database};

async fn store(db: &DatabaseConnection, key: &str, value: &str) {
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
            Expr::current_timestamp(),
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
    Migrator::run(&db, system_clock()).await.unwrap();
    let manager = SchemaManager::new(&db);

    for (key, before, after) in [
        (AUDIT_RETENTION_KEY, "180", "180"),
        (AUDIT_RETENTION_KEY, "1", "1"),
        (AUDIT_RETENTION_KEY, "0", "90"),
        (AUDIT_RETENTION_KEY, "-3", "90"),
        (AUDIT_RETENTION_KEY, "1.5", "90"),
        (AUDIT_RETENTION_KEY, "x", "90"),
        (INTERVAL_KEY, "30", "60"),
        (INTERVAL_KEY, "60", "60"),
        (INTERVAL_KEY, "86400", "86400"),
        (INTERVAL_KEY, "172800", "86400"),
        (INTERVAL_KEY, "0", "3600"),
        (INTERVAL_KEY, "x", "3600"),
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
    Migrator::run(&db, system_clock()).await.unwrap();
    assert_eq!(stored(&db, AUDIT_RETENTION_KEY).await, None);
    assert_eq!(stored(&db, INTERVAL_KEY).await, None);

    Migration.up(&SchemaManager::new(&db)).await.unwrap();

    assert_eq!(stored(&db, AUDIT_RETENTION_KEY).await, None);
    assert_eq!(stored(&db, INTERVAL_KEY).await, None);
    db.close().await.unwrap();
    database.cleanup().await;
}
