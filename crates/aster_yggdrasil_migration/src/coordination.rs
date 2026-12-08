//! Product migration policy. Forge owns the migration lock, its transaction, its own
//! tables and the schema check; this layer adds the SQLite table-rebuild policy (foreign-key
//! enforcement off during the run, a foreign-key check before the commit, the original mode
//! restored afterwards).

use aster_forge_db::{DriverError, DriverStage};
use aster_forge_db_migration::{
    ForgeMigrations, ForgeMigrationsError, ForgeReady, MigrationLockOptions, run_product_migrations,
};
use aster_forge_utils::error::OperatorDetail;
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseExecutor, DbBackend, DbErr, Statement,
};
use sea_orm_migration::{IntoSchemaManagerConnection, MigrationTrait};

use crate::{Migrator, MigratorTrait};

/// Migration lock namespace. A persistent deployment contract: it (and its derived PostgreSQL
/// advisory key) is the one previously released startup code used, so old and new instances
/// still serialize on the same lock.
// TODO(1.0): the pre-reverse-DNS lock name, kept so instances of earlier releases serialize on
// the same lock; rename when no supported upgrade starts from a release before the Forge adoption.
pub const MIGRATION_LOCK_NAMESPACE: &str = "aster_yggdrasil:database_migrations";

/// The Forge domains this product uses, one migration set each. Dropping one whose entries
/// already ran is refused at startup as an unknown history.
pub fn forge_migrations() -> ForgeMigrations {
    ForgeMigrations::new()
        .extend(aster_forge_runtime::migrations())
        .extend(aster_forge_tasks::migrations())
        .extend(aster_forge_config::migrations())
        .extend(aster_forge_mail::migrations())
        .extend(aster_forge_audit::migrations())
}

/// Why [`Migrator::run`] failed.
#[derive(Debug, thiserror::Error)]
pub enum MigrationRunError {
    /// SQLite rebuilds toggle a per-connection pragma, so the writer must be one connection.
    #[error(
        "SQLite migrations require a single-connection writer pool; the configured maximum is {maximum}"
    )]
    SqliteWriterPool {
        /// The writer pool's configured maximum.
        maximum: u32,
    },
    /// Reading or switching SQLite foreign-key enforcement failed.
    #[error("reading or switching SQLite foreign-key enforcement failed")]
    SqliteForeignKeys(#[source] DriverError),
    /// SQLite kept its foreign-key mode after a switch was requested.
    #[error("SQLite foreign-key enforcement remained {actual} after requesting {requested}")]
    SqliteForeignKeysUnchanged {
        /// The requested mode.
        requested: bool,
        /// The mode SQLite reported afterwards.
        actual: bool,
    },
    /// The Forge or product migrations failed; the variant names the step.
    #[error("the database migrations failed")]
    Migrations(#[source] ForgeMigrationsError),
}

impl MigrationRunError {
    /// The full diagnostic, with the driver's own messages, for the operator at startup only
    /// (stderr or the startup log). Never return it to a client: it may quote SQL and values.
    #[must_use]
    pub fn operator_detail(&self) -> OperatorDetail<'_> {
        match self {
            Self::Migrations(error) => error.operator_detail(),
            other => OperatorDetail::new(other).revealing(reveal_driver),
        }
    }
}

fn reveal_driver<'e>(
    link: &'e (dyn std::error::Error + 'static),
) -> Option<&'e (dyn std::error::Error + 'static)> {
    let driver = link.downcast_ref::<DriverError>()?;
    Some(driver.driver())
}

impl Migrator {
    /// Runs the pending Forge migrations, then this product's, under the cross-process
    /// migration lock, and returns the `ForgeReady` the Forge stores are built from. Startup
    /// and tests call this; `MigratorTrait::up` with explicit steps stays for historical
    /// schema fixtures only.
    ///
    /// On SQLite the writer must be a single connection: foreign-key enforcement is switched
    /// off for the table rebuilds, checked before the commit and restored afterwards, even
    /// when the migrations fail.
    ///
    /// # Errors
    ///
    /// [`MigrationRunError`] naming the failed step.
    pub async fn run(database: &DatabaseConnection) -> Result<ForgeReady, MigrationRunError> {
        let original_foreign_keys = if database.get_database_backend() == DbBackend::Sqlite {
            let maximum = database
                .get_sqlite_connection_pool()
                .options()
                .get_max_connections();
            if maximum != 1 {
                return Err(MigrationRunError::SqliteWriterPool { maximum });
            }
            Some(sqlite_foreign_keys_enabled(database).await?)
        } else {
            None
        };

        let outcome = async {
            if original_foreign_keys.is_some() {
                // SQLite ignores this pragma inside a transaction. The single-connection
                // writer keeps setup, migration and restore on the same physical connection.
                set_sqlite_foreign_keys(database, false).await?;
            }
            run_product_migrations::<StartupMigrator>(
                database,
                forge_migrations(),
                &MigrationLockOptions::new(MIGRATION_LOCK_NAMESPACE),
            )
            .await
            .map_err(MigrationRunError::Migrations)
        }
        .await;

        let Some(original_foreign_keys) = original_foreign_keys else {
            return outcome;
        };
        // Restore even if configuring the pragma or running the migrations failed. When both
        // fail, the migration failure is the one the operator acts on; the pragma is
        // per-connection and the failed start drops the connection.
        let restored = set_sqlite_foreign_keys(database, original_foreign_keys).await;
        let ready = outcome?;
        restored?;
        Ok(ready)
    }
}

/// [`Migrator`]'s migrations, run by `run_product_migrations` with the SQLite foreign-key
/// check inside the migration lock, before the commit.
struct StartupMigrator;

#[async_trait::async_trait]
impl MigratorTrait for StartupMigrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        Migrator::migrations()
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "run_product_migrations calls this under its migration lock; it delegates to the product migrator's default up"
    )]
    async fn up<'c, C>(db: C, steps: Option<u32>) -> Result<(), DbErr>
    where
        C: IntoSchemaManagerConnection<'c>,
    {
        let connection = db.into_database_executor();
        // Inspect under the migration lock, not before it: a competing process may have
        // completed the upgrade while this instance was waiting.
        let has_pending = !Self::get_pending_migrations(&connection).await?.is_empty();
        <Migrator as MigratorTrait>::up(reborrow(&connection), steps).await?;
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
}

fn reborrow<'a>(executor: &'a DatabaseExecutor<'_>) -> DatabaseExecutor<'a> {
    match executor {
        DatabaseExecutor::Connection(connection) => DatabaseExecutor::Connection(connection),
        DatabaseExecutor::Transaction(transaction) => DatabaseExecutor::Transaction(transaction),
        DatabaseExecutor::OwnedTransaction(transaction) => {
            DatabaseExecutor::Transaction(transaction)
        }
    }
}

async fn sqlite_foreign_keys_enabled(
    database: &DatabaseConnection,
) -> Result<bool, MigrationRunError> {
    let row = database
        .query_one_raw(Statement::from_string(
            DbBackend::Sqlite,
            "PRAGMA foreign_keys",
        ))
        .await
        .map_err(foreign_keys_error)?
        .ok_or_else(|| {
            foreign_keys_error(DbErr::RecordNotFound(
                "PRAGMA foreign_keys returned no row".to_owned(),
            ))
        })?;
    let enabled = row.try_get_by_index::<i64>(0).map_err(foreign_keys_error)?;
    Ok(enabled != 0)
}

async fn set_sqlite_foreign_keys(
    database: &DatabaseConnection,
    enabled: bool,
) -> Result<(), MigrationRunError> {
    let pragma = if enabled {
        "PRAGMA foreign_keys = ON"
    } else {
        "PRAGMA foreign_keys = OFF"
    };
    database
        .execute_raw(Statement::from_string(DbBackend::Sqlite, pragma))
        .await
        .map_err(foreign_keys_error)?;
    let actual = sqlite_foreign_keys_enabled(database).await?;
    if actual != enabled {
        return Err(MigrationRunError::SqliteForeignKeysUnchanged {
            requested: enabled,
            actual,
        });
    }
    Ok(())
}

fn foreign_keys_error(error: DbErr) -> MigrationRunError {
    MigrationRunError::SqliteForeignKeys(DriverError::new(DriverStage::Operation, error))
}

#[cfg(test)]
mod tests {
    use aster_forge_db::ExecuteSql;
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
            Migrator::run(&database).await.unwrap();
            Migrator::run(&database).await.unwrap();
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
        let error = Migrator::run(&database)
            .await
            .unwrap_err()
            .operator_detail()
            .to_string();
        assert!(error.contains("single-connection writer pool"));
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

    #[expect(
        clippy::disallowed_methods,
        reason = "steps the product migrator through a historical prefix to seed a pre-upgrade schema; Migrator::run only migrates to the head"
    )]
    #[tokio::test]
    async fn foreign_key_failure_rolls_back_schema_and_ledger_then_allows_retry() {
        for enabled in [false, true] {
            let database = database().await;
            let prefix = steps_before_texture_migration();
            Migrator::up(&database, Some(prefix)).await.unwrap();
            set_sqlite_foreign_keys(&database, false).await.unwrap();
            database
                .execute_sql("CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))")
                .await
                .unwrap();
            database
                .execute_sql("INSERT INTO broken_child VALUES (999)")
                .await
                .unwrap();
            set_sqlite_foreign_keys(&database, enabled).await.unwrap();

            let error = Migrator::run(&database)
                .await
                .unwrap_err()
                .operator_detail()
                .to_string();
            assert!(
                error.contains("foreign keys"),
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
                .execute_sql("DELETE FROM broken_child")
                .await
                .unwrap();
            Migrator::run(&database).await.unwrap();
            assert_eq!(
                sqlite_foreign_keys_enabled(&database).await.unwrap(),
                enabled
            );
        }
    }

    #[tokio::test]
    async fn no_pending_migrations_does_not_run_unrelated_integrity_audit() {
        let database = database().await;
        Migrator::run(&database).await.unwrap();
        set_sqlite_foreign_keys(&database, false).await.unwrap();
        database
            .execute_sql("CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))")
            .await
            .unwrap();
        database
            .execute_sql("INSERT INTO broken_child VALUES (999)")
            .await
            .unwrap();
        set_sqlite_foreign_keys(&database, true).await.unwrap();

        Migrator::run(&database).await.unwrap();
        assert!(sqlite_foreign_keys_enabled(&database).await.unwrap());
        assert_eq!(
            scalar(&database, "SELECT COUNT(*) FROM broken_child").await,
            1
        );
    }

    #[tokio::test]
    async fn pending_idempotent_upgrade_validates_before_recording_completion() {
        let database = database().await;
        Migrator::run(&database).await.unwrap();
        set_sqlite_foreign_keys(&database, false).await.unwrap();
        database
            .execute_sql("CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))")
            .await
            .unwrap();
        database
            .execute_sql("INSERT INTO broken_child VALUES (999)")
            .await
            .unwrap();
        database
            .execute_sql(
                "DELETE FROM seaql_migrations WHERE version='m20261129_000001_texture_assets_and_blobs'",
            )
            .await
            .unwrap();
        set_sqlite_foreign_keys(&database, true).await.unwrap();

        // The data migration is now idempotent, so the product coordinator
        // itself must reject the pre-existing violation before commit.
        let error = Migrator::run(&database)
            .await
            .unwrap_err()
            .operator_detail()
            .to_string();
        assert!(
            error.contains("foreign-key validation"),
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
            .execute_sql("DELETE FROM broken_child")
            .await
            .unwrap();
        Migrator::run(&database).await.unwrap();
    }

    #[tokio::test]
    async fn unknown_history_restores_foreign_keys_and_releases_transaction() {
        let database = database().await;
        Migrator::run(&database).await.unwrap();
        database
            .execute_sql("INSERT INTO seaql_migrations (version, applied_at) VALUES ('unknown', 1)")
            .await
            .unwrap();
        let error = Migrator::run(&database)
            .await
            .unwrap_err()
            .operator_detail()
            .to_string();
        assert!(error.contains("unknown"));
        assert!(sqlite_foreign_keys_enabled(&database).await.unwrap());
        database
            .execute_sql("DELETE FROM seaql_migrations WHERE version='unknown'")
            .await
            .unwrap();
        Migrator::run(&database).await.unwrap();
    }
}
