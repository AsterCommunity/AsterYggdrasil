use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

use aster_forge_db_migration::testing::ProductMigrationStop;

use super::{KEY, Migration, SETTING_KEY, TABLE, VALUE};
use crate::test_support::{migrate_until, test_database};

/// This migration, by name.
const MIGRATION: &str = "m20261230_000001_cors_origins_array";

async fn store(db: &DatabaseConnection, value: &str) {
    let insert = Query::insert()
        .into_table(Alias::new(TABLE))
        .columns([
            Alias::new(KEY),
            Alias::new(VALUE),
            Alias::new("value_type"),
            Alias::new("category"),
            Alias::new("description"),
            Alias::new("updated_at"),
        ])
        .values_panic([
            SETTING_KEY.into(),
            value.into(),
            "string".into(),
            "".into(),
            "".into(),
            Expr::current_timestamp(),
        ])
        .to_owned();
    db.execute(&insert).await.unwrap();
}

async fn stored_origins(db: &DatabaseConnection) -> Option<String> {
    let select = Query::select()
        .column(Alias::new(VALUE))
        .from(Alias::new(TABLE))
        .and_where(Expr::col(Alias::new(KEY)).eq(SETTING_KEY))
        .to_owned();
    db.query_one(&select)
        .await
        .unwrap()
        .map(|row| row.try_get_by_index(0).unwrap())
}

async fn stored_value_type(db: &DatabaseConnection) -> Option<String> {
    let select = Query::select()
        .column(Alias::new("value_type"))
        .from(Alias::new(TABLE))
        .and_where(Expr::col(Alias::new(KEY)).eq(SETTING_KEY))
        .to_owned();
    db.query_one(&select)
        .await
        .unwrap()
        .map(|row| row.try_get_by_index(0).unwrap())
}

/// The upgrade on a database holding `stored` before this migration, returning the stored value
/// and its `value_type` afterwards. A second run makes no further change.
async fn upgrade(prefix: &str, stored: Option<&str>) -> (Option<String>, Option<String>) {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    if let Some(value) = stored {
        store(&db, value).await;
    }
    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    let migrated = (stored_origins(&db).await, stored_value_type(&db).await);
    Migration.up(&SchemaManager::new(&db)).await.unwrap();
    assert_eq!(
        (stored_origins(&db).await, stored_value_type(&db).await),
        migrated
    );
    db.close().await.unwrap();
    database.cleanup().await;
    migrated
}

#[tokio::test]
async fn legacy_comma_separated_origins_become_a_json_array() {
    let (value, value_type) = upgrade(
        "ygg_cors_origins_legacy",
        Some(
            "https://a.example.com,chrome-extension://abcdefghijklmnopabcdefghijklmnop, ,https://b.example.com",
        ),
    )
    .await;
    assert_eq!(
        value.as_deref(),
        Some(
            r#"["https://a.example.com","chrome-extension://abcdefghijklmnopabcdefghijklmnop","https://b.example.com"]"#
        )
    );
    assert_eq!(value_type.as_deref(), Some("string_array"));
}

#[tokio::test]
async fn a_single_legacy_origin_becomes_a_one_item_json_array() {
    for (prefix, stored, expected) in [
        (
            "ygg_cors_origins_one_origin",
            "https://a.example.com",
            r#"["https://a.example.com"]"#,
        ),
        ("ygg_cors_origins_one_wildcard", "*", r#"["*"]"#),
    ] {
        let (value, value_type) = upgrade(prefix, Some(stored)).await;
        assert_eq!(value.as_deref(), Some(expected));
        assert_eq!(value_type.as_deref(), Some("string_array"));
    }
}

#[tokio::test]
async fn empty_and_blank_legacy_values_become_an_empty_json_array() {
    for (prefix, stored) in [
        ("ygg_cors_origins_empty", ""),
        ("ygg_cors_origins_blank", "   "),
    ] {
        let (value, value_type) = upgrade(prefix, Some(stored)).await;
        assert_eq!(value.as_deref(), Some("[]"));
        assert_eq!(value_type.as_deref(), Some("string_array"));
    }
}

#[tokio::test]
async fn an_existing_json_array_stays_unchanged() {
    let stored = r#"["https://panel.example.com"]"#;
    let (value, value_type) = upgrade("ygg_cors_origins_array", Some(stored)).await;
    assert_eq!(value.as_deref(), Some(stored));
    assert_eq!(value_type.as_deref(), Some("string"));
}

#[tokio::test]
async fn an_absent_setting_stays_absent() {
    let (value, value_type) = upgrade("ygg_cors_origins_absent", None).await;
    assert_eq!(value, None);
    assert_eq!(value_type, None);
}
