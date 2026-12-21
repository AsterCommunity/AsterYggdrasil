//! The visibility column's removal is observable: `up` drops it, `down` restores
//! it with the `private` default, and each side stays idempotent through its
//! column guard (#266). A reverted guard or a changed default fails here
//! instead of landing silently.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};

use aster_forge_db_migration::testing::ProductMigrationStop;

use crate::test_support::{migrate_until, test_database};

use super::Migration;

/// This migration, by name.
const MIGRATION: &str = "m20261220_000002_remove_texture_visibility";

/// Whether `minecraft_textures.visibility` exists, as the migration's guard reads it.
async fn has_visibility(db: &DatabaseConnection) -> bool {
    SchemaManager::new(db)
        .has_column("minecraft_textures", "visibility")
        .await
        .expect("the column probe should run")
}

/// The default the stored `visibility` column carries, as the backend reports it
/// (SQLite keeps it in the table's DDL; MySQL and PostgreSQL in the catalogs).
async fn visibility_default(db: &DatabaseConnection) -> String {
    let backend = db.get_database_backend();
    let sql = match backend {
        DbBackend::Sqlite => {
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'minecraft_textures'"
        }
        DbBackend::Postgres => {
            "SELECT column_default FROM information_schema.columns \
             WHERE table_name = 'minecraft_textures' AND column_name = 'visibility'"
        }
        DbBackend::MySql => {
            "SELECT column_default FROM information_schema.columns \
             WHERE table_name = 'minecraft_textures' AND column_name = 'visibility' \
             AND table_schema = DATABASE()"
        }
        other => panic!("{other:?} is not a tested backend"),
    };
    db.query_one_raw(Statement::from_string(backend, sql))
        .await
        .expect("the column default should be readable")
        .expect("the query returns a row")
        .try_get_by_index(0)
        .expect("the default is a string")
}

/// The beta.3 shape still carries the column: `up` drops it, a second `up`
/// no-ops through the guard, and `down` brings the column back with the
/// `private` default — twice, the same way.
#[tokio::test]
async fn up_drops_the_column_once_and_down_restores_the_private_default() {
    let database = test_database("ygg_remove_visibility").await;
    let db = database.connect().await;

    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    assert!(
        has_visibility(&db).await,
        "the beta.3 shape still carries the column"
    );

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    assert!(!has_visibility(&db).await, "up drops the column");

    // A second up runs against the already-dropped column: the guard, not the
    // backend, keeps it a no-op (the migrator would skip a recorded run).
    let manager = SchemaManager::new(&db);
    Migration
        .up(&manager)
        .await
        .expect("a repeated up should no-op");
    assert!(!has_visibility(&db).await);

    // Down restores the column; its default stays the operator-facing `private`.
    Migration
        .down(&manager)
        .await
        .expect("down should restore the column");
    assert!(has_visibility(&db).await);
    let restored = visibility_default(&db).await;
    assert!(
        restored.contains("private"),
        "the restored column defaults to private: {restored}"
    );

    // A second down no-ops through the same guard.
    Migration
        .down(&manager)
        .await
        .expect("a repeated down should no-op");
    assert!(has_visibility(&db).await);

    db.close().await.unwrap();
    database.cleanup().await;
}
