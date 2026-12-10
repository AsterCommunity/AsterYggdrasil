use aster_forge_db::ExecuteSql;
use aster_forge_db_migration::testing::{ProductMigrationStop, run_product_migrations_until};
use sea_orm_migration::MigratorTrait;
use sea_orm_migration::SchemaManager;
use sea_orm_migration::sea_orm::{ConnectOptions, ConnectionTrait, Database, DbBackend, Statement};

use super::*;
use crate::test_support::{client_secret_keys, system_clock};

async fn database() -> DatabaseConnection {
    let mut options = ConnectOptions::new("sqlite::memory:");
    options.max_connections(1).min_connections(1);
    Database::connect(options).await.unwrap()
}

async fn scalar(database: &DatabaseConnection, sql: &str) -> i64 {
    database
        .query_one_raw(Statement::from_string(DbBackend::Sqlite, sql))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[test]
fn lock_identity_matches_previously_released_startup() {
    let options = database_migration_lock_options();
    assert_eq!(options.namespace(), "aster_yggdrasil:database_migrations");
    // Forge's namespace-derived key must not be replaced with Drive's key.
    assert_eq!(options.postgres_advisory_key(), -6_313_921_381_952_317_544);
    assert_eq!(options.mysql_timeout_seconds(), 300);
    assert_eq!(options.existing_install_markers(), EXISTING_INSTALL_MARKERS);
}

/// The product's own history, table rebuilds of referenced tables included, migrates on SQLite
/// with foreign keys on or off, and the connection keeps its setting.
#[tokio::test]
async fn full_upgrade_keeps_either_foreign_key_setting_and_is_idempotent() {
    for (setting, enabled) in [("OFF", 0), ("ON", 1)] {
        let database = database().await;
        database
            .execute_sql(&format!("PRAGMA foreign_keys = {setting}"))
            .await
            .unwrap();
        Migrator::run(&database, system_clock(), &client_secret_keys())
            .await
            .unwrap();
        Migrator::run(&database, system_clock(), &client_secret_keys())
            .await
            .unwrap();
        assert_eq!(scalar(&database, "PRAGMA foreign_keys").await, enabled);
        assert_eq!(
            usize::try_from(scalar(&database, "SELECT COUNT(*) FROM seaql_migrations").await)
                .unwrap(),
            Migrator::migrations().len()
        );
        assert!(
            database
                .query_all_raw(Statement::from_string(
                    DbBackend::Sqlite,
                    "PRAGMA foreign_key_check"
                ))
                .await
                .unwrap()
                .is_empty()
        );
    }
}

/// A database holding an installation's tables without its migration history is refused before
/// anything is created, for each marker on its own.
#[tokio::test]
async fn an_installation_without_its_history_is_refused_before_any_change() {
    for marker in EXISTING_INSTALL_MARKERS {
        let database = database().await;
        database
            .execute_sql(&format!("CREATE TABLE {marker} (id INTEGER PRIMARY KEY)"))
            .await
            .unwrap();

        let error = Migrator::run(&database, system_clock(), &client_secret_keys())
            .await
            .unwrap_err();
        assert!(
            matches!(
                &error,
                MigrateError::Migrations(ForgeMigrationsError::UnanchoredProductHistory(unanchored))
                    if unanchored.markers == vec![*marker]
            ),
            "{marker}: {error}"
        );
        assert_eq!(
            scalar(
                &database,
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'",
            )
            .await,
            1,
            "{marker}: nothing but the marker table exists"
        );
    }
}

/// A row that the texture rebuild leaves without its parent fails the rebuild's own foreign-key
/// check, which rolls the whole run back; the connection keeps its foreign-key setting, and the
/// run succeeds once the row is gone.
#[tokio::test]
async fn a_foreign_key_violation_rolls_the_texture_rebuild_back_then_allows_a_retry() {
    for (setting, enabled) in [("OFF", 0), ("ON", 1)] {
        let database = database().await;
        run_product_migrations_until::<Migrator>(
            &database,
            forge_migrations(),
            &database_migration_lock_options(),
            ProductMigrationStop::Before("m20261129_000001_texture_assets_and_blobs"),
            system_clock(),
        )
        .await
        .unwrap();
        let applied = scalar(&database, "SELECT COUNT(*) FROM seaql_migrations").await;
        database
            .execute_sql("PRAGMA foreign_keys = OFF")
            .await
            .unwrap();
        database
            .execute_sql("CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))")
            .await
            .unwrap();
        database
            .execute_sql("INSERT INTO broken_child VALUES (999)")
            .await
            .unwrap();
        database
            .execute_sql(&format!("PRAGMA foreign_keys = {setting}"))
            .await
            .unwrap();

        let MigrateError::Migrations(error) =
            Migrator::run(&database, system_clock(), &client_secret_keys())
                .await
                .unwrap_err()
        else {
            panic!("the migrations fail");
        };
        assert!(
            matches!(&error, ForgeMigrationsError::ProductMigrations(_)),
            "{error}"
        );
        assert!(
            error
                .operator_detail()
                .to_string()
                .contains("texture rebuild would violate foreign keys"),
            "{}",
            error.operator_detail()
        );
        assert_eq!(scalar(&database, "PRAGMA foreign_keys").await, enabled);
        assert_eq!(
            scalar(&database, "SELECT COUNT(*) FROM seaql_migrations").await,
            applied
        );
        let manager = SchemaManager::new(&database);
        assert!(
            manager
                .has_column("minecraft_textures", "hash")
                .await
                .unwrap()
        );
        for table in [
            "minecraft_texture_blobs",
            "wardrobe_items",
            "texture_library_rounds",
        ] {
            assert!(!manager.has_table(table).await.unwrap(), "{table}");
        }

        database
            .execute_sql("DELETE FROM broken_child")
            .await
            .unwrap();
        Migrator::run(&database, system_clock(), &client_secret_keys())
            .await
            .unwrap();
        assert_eq!(scalar(&database, "PRAGMA foreign_keys").await, enabled);
    }
}
