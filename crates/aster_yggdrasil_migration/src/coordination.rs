//! Product migration policy. Forge owns backend locking and transaction finalization.

use aster_forge_db_migration::{MigrationLockOptions, with_migration_lock};
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseExecutor, DbBackend, DbErr, Statement,
};

use crate::{Migrator, MigratorTrait};

// Preserve the namespace (and its derived PostgreSQL advisory key) used by
// previously released startup code so old and new instances still coordinate.
const MIGRATION_LOCK_NAMESPACE: &str = "aster_yggdrasil:database_migrations";

impl Migrator {
    /// Applies a bounded schema prefix directly, or the complete product upgrade.
    ///
    /// Like AsterDrive, explicit steps use SeaORM directly for historical fixtures.
    /// Startup must use `None`: Forge coordinates PostgreSQL/MySQL sessions and
    /// SQLite transactions, while this product layer handles SQLite table rebuilds.
    /// Call before exposing the writer to application tasks.
    pub async fn up(database: &DatabaseConnection, steps: Option<u32>) -> Result<(), DbErr> {
        if steps.is_some() {
            return <Self as MigratorTrait>::up(database, steps).await;
        }

        let original_foreign_keys = if database.get_database_backend() == DbBackend::Sqlite {
            let maximum = database
                .get_sqlite_connection_pool()
                .options()
                .get_max_connections();
            if maximum != 1 {
                return Err(DbErr::Migration(format!(
                    "SQLite migrations require a single-connection writer pool; configured maximum is {maximum}"
                )));
            }
            Some(sqlite_foreign_keys_enabled(database).await?)
        } else {
            None
        };

        let operation_result = async {
            if original_foreign_keys.is_some() {
                // SQLite ignores this pragma inside a transaction. The
                // single-connection writer keeps setup, migration, and restore
                // on the same physical connection.
                set_sqlite_foreign_keys(database, false).await?;
            }
            with_migration_lock(
                database,
                &MigrationLockOptions::new(MIGRATION_LOCK_NAMESPACE),
                |connection| Box::pin(apply_pending_migrations(connection)),
            )
            .await
        }
        .await;

        let Some(original_foreign_keys) = original_foreign_keys else {
            return operation_result;
        };
        // Restore even if configuring the pragma or running the migration failed.
        let restore_result = set_sqlite_foreign_keys(database, original_foreign_keys).await;
        match (operation_result, restore_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
            (Err(error), Err(restore_error)) => Err(DbErr::Migration(format!(
                "{error}; additionally failed to restore SQLite foreign-key state: {restore_error}"
            ))),
        }
    }
}

async fn apply_pending_migrations(connection: DatabaseExecutor<'_>) -> Result<(), DbErr> {
    // Inspect under the migration lock, not before it: a competing process may
    // have completed the upgrade while this instance was waiting.
    let has_pending = !Migrator::get_pending_migrations(&connection)
        .await?
        .is_empty();
    match &connection {
        DatabaseExecutor::Connection(database) => {
            <Migrator as MigratorTrait>::up(*database, None).await?
        }
        DatabaseExecutor::Transaction(transaction) => {
            <Migrator as MigratorTrait>::up(*transaction, None).await?
        }
        DatabaseExecutor::OwnedTransaction(transaction) => {
            <Migrator as MigratorTrait>::up(transaction, None).await?
        }
    }
    if has_pending && connection.get_database_backend() == DbBackend::Sqlite {
        let violations = connection
            .query_all_raw(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA foreign_key_check",
            ))
            .await?;
        if !violations.is_empty() {
            return Err(DbErr::Migration(format!(
                "SQLite schema migrations failed foreign-key validation: {} violation(s)",
                violations.len()
            )));
        }
    }
    Ok(())
}

async fn sqlite_foreign_keys_enabled(database: &DatabaseConnection) -> Result<bool, DbErr> {
    let row = database
        .query_one_raw(Statement::from_string(
            DbBackend::Sqlite,
            "PRAGMA foreign_keys",
        ))
        .await?
        .ok_or_else(|| DbErr::Migration("SQLite foreign-key status returned no row".into()))?;
    Ok(row.try_get_by_index::<i64>(0)? != 0)
}

async fn set_sqlite_foreign_keys(
    database: &DatabaseConnection,
    enabled: bool,
) -> Result<(), DbErr> {
    database
        .execute_unprepared(if enabled {
            "PRAGMA foreign_keys = ON"
        } else {
            "PRAGMA foreign_keys = OFF"
        })
        .await?;
    let actual = sqlite_foreign_keys_enabled(database).await?;
    if actual != enabled {
        return Err(DbErr::Migration(format!(
            "SQLite foreign-key state remained {actual} after requesting {enabled}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use sea_orm_migration::SchemaManager;
    use sea_orm_migration::sea_orm::{ConnectOptions, Database};

    use super::*;

    async fn database() -> DatabaseConnection {
        let mut options = ConnectOptions::new("sqlite::memory:");
        options.max_connections(1).min_connections(1);
        Database::connect(options).await.unwrap()
    }

    /// Schema steps applied before the texture asset/blob migration, the
    /// one whose rebuild these rollback tests exercise.
    fn steps_before_texture_migration() -> u32 {
        let index = Migrator::migrations()
            .iter()
            .position(|migration| migration.name() == "m20261129_000001_texture_assets_and_blobs")
            .unwrap();
        u32::try_from(index).unwrap()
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
        let options = MigrationLockOptions::new(MIGRATION_LOCK_NAMESPACE);
        assert_eq!(options.namespace(), "aster_yggdrasil:database_migrations");
        // Forge's namespace-derived key must not be replaced with Drive's key.
        assert_eq!(options.postgres_advisory_key(), -6_313_921_381_952_317_544);
        assert_eq!(options.mysql_timeout_seconds(), 300);
    }

    #[tokio::test]
    async fn full_upgrade_preserves_both_original_foreign_key_modes_and_is_idempotent() {
        for enabled in [false, true] {
            let database = database().await;
            set_sqlite_foreign_keys(&database, enabled).await.unwrap();
            Migrator::up(&database, None).await.unwrap();
            Migrator::up(&database, None).await.unwrap();
            assert_eq!(
                sqlite_foreign_keys_enabled(&database).await.unwrap(),
                enabled
            );
            assert_eq!(
                usize::try_from(scalar(&database, "SELECT COUNT(*) FROM seaql_migrations").await)
                    .unwrap(),
                Migrator::migrations().len()
            );
        }
    }

    #[tokio::test]
    async fn multiple_writer_connections_are_rejected_before_pragma_or_schema_changes() {
        let mut options = ConnectOptions::new("sqlite::memory:");
        options.max_connections(2).min_connections(1);
        let database = Database::connect(options).await.unwrap();
        let original = sqlite_foreign_keys_enabled(&database).await.unwrap();
        let error = Migrator::up(&database, None).await.unwrap_err();
        assert!(error.to_string().contains("single-connection writer pool"));
        assert_eq!(
            sqlite_foreign_keys_enabled(&database).await.unwrap(),
            original
        );
        assert!(
            !SchemaManager::new(&database)
                .has_table("seaql_migrations")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn foreign_key_failure_rolls_back_schema_and_ledger_then_allows_retry() {
        for enabled in [false, true] {
            let database = database().await;
            let prefix = steps_before_texture_migration();
            Migrator::up(&database, Some(prefix)).await.unwrap();
            set_sqlite_foreign_keys(&database, false).await.unwrap();
            database
                .execute_unprepared(
                    "CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))",
                )
                .await
                .unwrap();
            database
                .execute_unprepared("INSERT INTO broken_child VALUES (999)")
                .await
                .unwrap();
            set_sqlite_foreign_keys(&database, enabled).await.unwrap();

            let error = Migrator::up(&database, None).await.unwrap_err();
            assert!(
                error.to_string().contains("foreign keys"),
                "unexpected migration error: {error}"
            );
            assert_eq!(
                sqlite_foreign_keys_enabled(&database).await.unwrap(),
                enabled
            );
            assert_eq!(
                scalar(&database, "SELECT COUNT(*) FROM seaql_migrations").await,
                i64::from(prefix)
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
                .execute_unprepared("DELETE FROM broken_child")
                .await
                .unwrap();
            Migrator::up(&database, None).await.unwrap();
            assert_eq!(
                sqlite_foreign_keys_enabled(&database).await.unwrap(),
                enabled
            );
        }
    }

    #[tokio::test]
    async fn no_pending_migrations_does_not_run_unrelated_integrity_audit() {
        let database = database().await;
        Migrator::up(&database, None).await.unwrap();
        set_sqlite_foreign_keys(&database, false).await.unwrap();
        database
            .execute_unprepared("CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))")
            .await
            .unwrap();
        database
            .execute_unprepared("INSERT INTO broken_child VALUES (999)")
            .await
            .unwrap();
        set_sqlite_foreign_keys(&database, true).await.unwrap();

        Migrator::up(&database, None).await.unwrap();
        assert!(sqlite_foreign_keys_enabled(&database).await.unwrap());
        assert_eq!(
            scalar(&database, "SELECT COUNT(*) FROM broken_child").await,
            1
        );
    }

    #[tokio::test]
    async fn pending_idempotent_upgrade_validates_before_recording_completion() {
        let database = database().await;
        Migrator::up(&database, None).await.unwrap();
        set_sqlite_foreign_keys(&database, false).await.unwrap();
        database
            .execute_unprepared("CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))")
            .await
            .unwrap();
        database
            .execute_unprepared("INSERT INTO broken_child VALUES (999)")
            .await
            .unwrap();
        database
            .execute_unprepared(
                "DELETE FROM seaql_migrations WHERE version='m20261129_000001_texture_assets_and_blobs'",
            )
            .await
            .unwrap();
        set_sqlite_foreign_keys(&database, true).await.unwrap();

        // The data migration is now idempotent, so the product coordinator
        // itself must reject the pre-existing violation before commit.
        let error = Migrator::up(&database, None).await.unwrap_err();
        assert!(
            error.to_string().contains("foreign-key validation"),
            "unexpected migration error: {error}"
        );
        assert!(sqlite_foreign_keys_enabled(&database).await.unwrap());
        assert_eq!(
            scalar(
                &database,
                "SELECT COUNT(*) FROM seaql_migrations WHERE version='m20261129_000001_texture_assets_and_blobs'",
            )
            .await,
            0
        );
        database
            .execute_unprepared("DELETE FROM broken_child")
            .await
            .unwrap();
        Migrator::up(&database, None).await.unwrap();
    }

    #[tokio::test]
    async fn unknown_history_restores_foreign_keys_and_releases_transaction() {
        let database = database().await;
        Migrator::up(&database, None).await.unwrap();
        database
            .execute_unprepared(
                "INSERT INTO seaql_migrations (version, applied_at) VALUES ('unknown', 1)",
            )
            .await
            .unwrap();
        let error = Migrator::up(&database, None).await.unwrap_err();
        assert!(error.to_string().contains("unknown"));
        assert!(sqlite_foreign_keys_enabled(&database).await.unwrap());
        database
            .execute_unprepared("DELETE FROM seaql_migrations WHERE version='unknown'")
            .await
            .unwrap();
        Migrator::up(&database, None).await.unwrap();
    }
}
