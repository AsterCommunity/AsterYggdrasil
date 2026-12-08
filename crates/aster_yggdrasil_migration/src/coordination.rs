//! Product migration policy. Forge owns the migration lock, its transaction, its own
//! tables, the schema check and, on SQLite, the table-rebuild safety: a single-connection
//! writer, foreign keys off during the run, `PRAGMA foreign_key_check` before the commit and the
//! connection's own setting restored on every path.

use aster_forge_db::clock::Clock;
use aster_forge_db_migration::{
    ForgeMigrations, ForgeMigrationsError, ForgeReady, MigrationLockOptions, run_product_migrations,
};
use sea_orm_migration::sea_orm::DatabaseConnection;

use crate::Migrator;

/// Migration lock namespace. A persistent deployment contract: it (and its derived PostgreSQL
/// advisory key) is the one startup has used since v0.1.0-beta.2, so instances of beta.2 and
/// later serialize on the same lock. v0.1.0-beta.1 took no migration lock at all, which is one
/// reason an upgrade stops every running instance first.
// TODO(1.0): the pre-reverse-DNS lock name, kept so beta.2 and later instances serialize on the
// same lock; rename when no supported upgrade starts from a release before the Forge adoption.
pub const MIGRATION_LOCK_NAMESPACE: &str = "aster_yggdrasil:database_migrations";

/// Tables whose presence proves an existing installation: every released version created them
/// in its first migration (`m20260606_000001_foundation_schema`). A database that holds one of
/// them under an empty product history (a dump restored without its ledger, or the wrong
/// database) is refused before any migration runs, instead of being treated as new.
const EXISTING_INSTALL_MARKERS: &[&str] = &["users", "user_profiles", "auth_sessions"];

/// The options every product migration run and history inspection uses: the lock identity and
/// the install markers. No upgrade floor is declared: every released version upgrades directly.
#[must_use]
pub fn database_migration_lock_options() -> MigrationLockOptions {
    MigrationLockOptions::new(MIGRATION_LOCK_NAMESPACE)
        .with_existing_install_markers(EXISTING_INSTALL_MARKERS)
}

/// The Forge domains this product uses, one migration set each. Dropping one whose entries
/// already ran is refused at startup as an unknown history.
pub fn forge_migrations() -> ForgeMigrations {
    ForgeMigrations::new()
        .extend(aster_forge_runtime::migrations())
        .extend(aster_forge_tasks::migrations())
        .extend(aster_forge_config::migrations())
        .extend(aster_forge_mail::migrations())
        .extend(aster_forge_audit::migrations())
        .extend(aster_forge_auth::verification::migrations())
}

impl Migrator {
    /// Runs the pending Forge migrations, then this product's, under the cross-process
    /// migration lock, and returns the `ForgeReady` the Forge stores are built from; those
    /// stores read `clock`, the process's own. Startup and tests call this;
    /// `MigratorTrait::up` with explicit steps stays for historical schema fixtures only.
    ///
    /// It refuses, before anything changes, a history it cannot continue (see
    /// [`database_migration_lock_options`]). On SQLite the writer must be a single connection
    /// (Forge refuses another pool before touching it).
    ///
    /// # Errors
    ///
    /// [`ForgeMigrationsError`] naming the failed step; its `operator_detail` carries the
    /// driver's message for the operator at startup.
    pub async fn run(
        database: &DatabaseConnection,
        clock: Clock,
    ) -> Result<ForgeReady, ForgeMigrationsError> {
        run_product_migrations::<Self>(
            database,
            forge_migrations(),
            &database_migration_lock_options(),
            clock,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use aster_forge_db::ExecuteSql;
    use sea_orm_migration::MigratorTrait;
    use sea_orm_migration::sea_orm::{
        ConnectOptions, ConnectionTrait, Database, DbBackend, Statement,
    };

    use super::*;
    use crate::test_support::system_clock;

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
    }

    /// The product's own history, table rebuilds of referenced tables included, migrates on
    /// SQLite with foreign keys on or off, and the connection keeps its setting.
    #[tokio::test]
    async fn full_upgrade_keeps_either_foreign_key_setting_and_is_idempotent() {
        for (setting, enabled) in [("OFF", 0), ("ON", 1)] {
            let database = database().await;
            database
                .execute_sql(&format!("PRAGMA foreign_keys = {setting}"))
                .await
                .unwrap();
            Migrator::run(&database, system_clock()).await.unwrap();
            Migrator::run(&database, system_clock()).await.unwrap();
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

    /// A database holding an installation's tables without its migration history is refused
    /// before anything is created, for each marker on its own.
    #[tokio::test]
    async fn an_installation_without_its_history_is_refused_before_any_change() {
        for marker in EXISTING_INSTALL_MARKERS {
            let database = database().await;
            database
                .execute_sql(&format!("CREATE TABLE {marker} (id INTEGER PRIMARY KEY)"))
                .await
                .unwrap();

            let error = Migrator::run(&database, system_clock()).await.unwrap_err();
            assert!(
                matches!(
                    &error,
                    ForgeMigrationsError::UnanchoredProductHistory(unanchored)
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
}
