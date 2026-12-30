//! `up` drops `minecraft_profiles.texture_model` and `uploadable_textures`, repeated runs
//! no-op, and `down` restores both columns with the defaults every old row carried.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseBackend as DbBackend, DatabaseConnection, Statement,
};

use aster_forge_db_migration::testing::ProductMigrationStop;

use crate::test_support::{migrate_until, test_database};

use super::{Migration, TABLE, TEXTURE_MODEL, UPLOADABLE_TEXTURES};

/// This migration, by name.
const MIGRATION: &str = "m20261230_000004_drop_profile_texture_model";

async fn has_column(db: &DatabaseConnection, column: &str) -> bool {
    SchemaManager::new(db)
        .has_column(TABLE, column)
        .await
        .expect("the column probe should run")
}

async fn column_default(db: &DatabaseConnection, column: &str) -> String {
    let backend = db.get_database_backend();
    match backend {
        DbBackend::Sqlite => {
            let rows = db
                .query_all_raw(Statement::from_string(
                    backend,
                    "PRAGMA table_info(minecraft_profiles)".to_owned(),
                ))
                .await
                .expect("the profile columns should query");
            let row = rows
                .into_iter()
                .find(|row| {
                    row.try_get_by_index::<String>(1)
                        .is_ok_and(|name| name == column)
                })
                .expect("the restored column exists");
            row.try_get_by_index::<Option<String>>(4)
                .expect("the column default decodes")
                .expect("the restored column has a default")
        }
        DbBackend::Postgres => {
            let sql = format!(
                "SELECT column_default FROM information_schema.columns \
                 WHERE table_schema = current_schema() AND table_name = 'minecraft_profiles' \
                 AND column_name = '{column}'"
            );
            db.query_one_raw(Statement::from_string(backend, sql))
                .await
                .expect("the column default should query")
                .expect("the restored column exists")
                .try_get_by_index::<Option<String>>(0)
                .expect("the column default decodes")
                .expect("the restored column has a default")
        }
        DbBackend::MySql => {
            let sql = format!(
                "SELECT column_default FROM information_schema.columns \
                 WHERE table_schema = DATABASE() AND table_name = 'minecraft_profiles' \
                 AND column_name = '{column}'"
            );
            db.query_one_raw(Statement::from_string(backend, sql))
                .await
                .expect("the column default should query")
                .expect("the restored column exists")
                .try_get_by_index::<Option<String>>(0)
                .expect("the column default decodes")
                .expect("the restored column has a default")
        }
        other => panic!("{other:?} is not a tested backend"),
    }
}

#[tokio::test]
async fn up_drops_both_columns_once_and_down_restores_the_defaults() {
    let database = test_database("ygg_drop_profile_texture_model").await;
    let db = database.connect().await;

    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    assert!(has_column(&db, TEXTURE_MODEL).await);
    assert!(has_column(&db, UPLOADABLE_TEXTURES).await);

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    assert!(!has_column(&db, TEXTURE_MODEL).await);
    assert!(!has_column(&db, UPLOADABLE_TEXTURES).await);

    let manager = SchemaManager::new(&db);
    Migration
        .up(&manager)
        .await
        .expect("a repeated up should no-op");
    assert!(!has_column(&db, TEXTURE_MODEL).await);
    assert!(!has_column(&db, UPLOADABLE_TEXTURES).await);

    Migration
        .down(&manager)
        .await
        .expect("down should restore both columns");
    assert!(has_column(&db, TEXTURE_MODEL).await);
    assert!(has_column(&db, UPLOADABLE_TEXTURES).await);
    assert!(
        column_default(&db, TEXTURE_MODEL)
            .await
            .to_ascii_lowercase()
            .contains("default")
    );
    assert!(
        column_default(&db, UPLOADABLE_TEXTURES)
            .await
            .to_ascii_lowercase()
            .contains("skin,cape")
    );

    Migration
        .down(&manager)
        .await
        .expect("a repeated down should no-op");
    assert!(has_column(&db, TEXTURE_MODEL).await);
    assert!(has_column(&db, UPLOADABLE_TEXTURES).await);

    db.close().await.unwrap();
    database.cleanup().await;
}
