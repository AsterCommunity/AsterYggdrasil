//! One database per test on the configured backend (`test_support::test_database`), and the
//! migration runs.

use aster_forge_db::schema::ForgeReady;
use aster_forge_db_migration::testing::{ProductMigrationStop, run_product_migrations_until};
use aster_forge_db_migration::{
    ForgeMigrationsError, MigrationLockOptions, run_product_migrations,
};
use aster_forge_test::database::TestDatabase;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use crate::test_support::{client_secret_keys, system_clock, test_database};
use crate::{MigrateError, Migrator, database_migration_lock_options, forge_migrations};

/// A database and a pool on it.
pub(super) struct Database {
    fixture: TestDatabase,
    pub(super) db: DatabaseConnection,
}

impl Database {
    /// An empty database on the configured backend.
    pub(super) async fn new(prefix: &str) -> Self {
        let fixture = test_database(prefix).await;
        let db = fixture.connect().await;
        Self { fixture, db }
    }

    /// Closes the pool and drops the database.
    pub(super) async fn cleanup(self) {
        self.db.close().await.unwrap();
        self.fixture.cleanup().await;
    }

    pub(super) fn backend(&self) -> DatabaseBackend {
        self.db.get_database_backend()
    }
}

fn options() -> MigrationLockOptions {
    database_migration_lock_options()
}

/// The production run, stopped before or through a product migration.
pub(super) async fn migrate_until(db: &DatabaseConnection, stop: ProductMigrationStop) {
    run_product_migrations_until::<Migrator>(
        db,
        forge_migrations(),
        &options(),
        stop,
        system_clock(),
    )
    .await
    .unwrap_or_else(|error| panic!("migrating until {stop:?}: {error}"));
}

/// The production run of every pending migration, with the test master key.
pub(super) async fn migrate(db: &DatabaseConnection) -> Result<ForgeReady, MigrateError> {
    Migrator::run(db, system_clock(), &client_secret_keys()).await
}

/// The migration failure behind a run that failed in its first step.
pub(super) fn migrations_error(error: MigrateError) -> ForgeMigrationsError {
    match error {
        MigrateError::Migrations(error) => error,
        MigrateError::SealClientSecrets(error) => panic!("the migrations ran: {error:?}"),
    }
}

/// The first step of [`Migrator::run`] alone: the migrations without the seal after them, as a
/// run that stopped between its two steps leaves the database.
pub(super) async fn migrate_without_seal(
    db: &DatabaseConnection,
) -> Result<ForgeReady, ForgeMigrationsError> {
    run_product_migrations::<Migrator>(db, forge_migrations(), &options(), system_clock()).await
}

/// The first column of the first row, as an integer.
pub(super) async fn scalar(db: &impl ConnectionTrait, sql: &str) -> i64 {
    db.query_one_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .unwrap_or_else(|| panic!("{sql}: no row"))
        .try_get_by_index(0)
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// Whether the product history records `name`.
pub(super) async fn recorded(db: &impl ConnectionTrait, name: &str) -> bool {
    scalar(
        db,
        &format!("SELECT COUNT(*) FROM seaql_migrations WHERE version = '{name}'"),
    )
    .await
        > 0
}

/// Whether `table` exists.
pub(super) async fn has_table(db: &DatabaseConnection, table: &str) -> bool {
    sea_orm_migration::SchemaManager::new(db)
        .has_table(table)
        .await
        .unwrap()
}

/// The collation of `table.column` on MySQL.
pub(super) async fn mysql_collation(db: &DatabaseConnection, table: &str, column: &str) -> String {
    db.query_one_raw(Statement::from_sql_and_values(
        DatabaseBackend::MySql,
        "SELECT COLLATION_NAME FROM information_schema.COLUMNS \
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? AND COLUMN_NAME = ?",
        [table.into(), column.into()],
    ))
    .await
    .unwrap()
    .unwrap_or_else(|| panic!("no column {table}.{column}"))
    .try_get_by_index(0)
    .unwrap()
}
