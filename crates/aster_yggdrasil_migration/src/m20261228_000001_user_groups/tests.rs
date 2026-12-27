//! The user-group migration creates the table and adds the nullable membership column without
//! seeding rows (startup seeds the default group); down removes both parts and up recreates them.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, Statement};

use aster_forge_db_migration::testing::ProductMigrationStop;

use crate::test_support::{migrate_until, test_database};

use super::Migration;

const MIGRATION: &str = "m20261228_000001_user_groups";

async fn has_column(db: &sea_orm::DatabaseConnection, table: &str, column: &str) -> bool {
    SchemaManager::new(db)
        .has_column(table, column)
        .await
        .expect("the column probe should run")
}

async fn user_group_count(db: &sea_orm::DatabaseConnection) -> i64 {
    let backend = db.get_database_backend();
    let row = db
        .query_one_raw(Statement::from_string(
            backend,
            "SELECT COUNT(*) FROM user_groups".to_owned(),
        ))
        .await
        .expect("the user group count should query")
        .expect("COUNT returns a row");
    row.try_get_by_index(0).expect("count decodes as i64")
}

#[tokio::test]
async fn up_creates_the_table_and_column_once_and_down_reverses_it() {
    let database = test_database("ygg_user_groups").await;
    let db = database.connect().await;

    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    assert!(!has_column(&db, "account_profiles", "user_group_id").await);

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    assert!(has_column(&db, "account_profiles", "user_group_id").await);
    assert_eq!(user_group_count(&db).await, 0);

    // A repeated up no-ops through its guards.
    let manager = SchemaManager::new(&db);
    Migration.up(&manager).await.expect("a repeated up no-ops");
    assert_eq!(user_group_count(&db).await, 0);

    Migration
        .down(&manager)
        .await
        .expect("down removes the table and column");
    assert!(!has_column(&db, "account_profiles", "user_group_id").await);
    let table_exists = manager
        .has_table("user_groups")
        .await
        .expect("the table probe should run");
    assert!(!table_exists);

    Migration
        .up(&manager)
        .await
        .expect("up recreates the table and column");
    assert!(has_column(&db, "account_profiles", "user_group_id").await);
    assert_eq!(user_group_count(&db).await, 0);

    db.close().await.unwrap();
    database.cleanup().await;
}
