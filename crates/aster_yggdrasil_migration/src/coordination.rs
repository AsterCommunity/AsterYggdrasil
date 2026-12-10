//! Product migration policy. Forge owns the migration lock, its transaction, its own tables, the
//! schema check and, on SQLite, the table-rebuild safety: a single-connection writer, foreign
//! keys off during the run, `PRAGMA foreign_key_check` before the commit and the connection's own
//! setting restored on every path.

use aster_forge_db::clock::Clock;
use aster_forge_db::schema::ForgeReady;
use aster_forge_db_migration::{
    ForgeMigrations, ForgeMigrationsError, MigrationLockOptions, run_product_migrations,
};
use sea_orm_migration::sea_orm::DatabaseConnection;

use crate::Migrator;

/// Migration lock namespace. A persistent deployment contract: it (and its derived PostgreSQL
/// advisory key) is the one startup has used since v0.1.0-beta.2, so instances of beta.2 and
/// later serialize on the same lock.
// TODO(1.0): the pre-reverse-DNS lock name, kept so released instances serialize on the same
// lock; rename when no supported upgrade starts from a release before the Forge adoption.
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
        .extend(aster_forge_config::system::migrations())
        .extend(aster_forge_mail::migrations())
        .extend(aster_forge_audit::migrations())
        .extend(aster_forge_auth::accounts::migrations())
        .extend(aster_forge_auth::external::store::migrations())
}

impl Migrator {
    /// Runs the pending Forge migrations, then this product's, under the cross-process migration
    /// lock, and returns the `ForgeReady` the Forge stores are built from; those stores read
    /// `clock`, the process's own. Startup and tests call this; nothing calls
    /// `MigratorTrait::up` directly.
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
mod tests;
