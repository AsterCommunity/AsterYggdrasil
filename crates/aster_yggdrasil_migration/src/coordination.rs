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
use crate::secrets::{SealStagedSecretsError, SecretKeys, seal_staged_secrets};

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
        .extend(aster_forge_auth::verification::migrations())
}

/// Why [`Migrator::run`] failed.
#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    /// A Forge or product migration step failed or was refused; nothing after it ran.
    #[error(transparent)]
    Migrations(#[from] ForgeMigrationsError),
    /// The migrations ran, but the secrets they staged were not sealed: they stay staged, and
    /// nothing reads them until a run seals them.
    #[error(
        "the migrations ran, but the secrets they staged (external sign-in client secrets, the \
         SMTP password, the Yggdrasil signing key) are not sealed yet; fix the cause below and \
         start again with the same `secrets.master_key`: the next start seals them before \
         anything reads them"
    )]
    SealStagedSecrets(#[source] SealStagedSecretsError),
}

impl Migrator {
    /// Runs the pending Forge migrations, then this product's, under the cross-process migration
    /// lock, then seals the secrets a migration staged with `keys` (under the same lock
    /// identity: Forge gives product migrations no key, so the seal is a second locked step of
    /// this one entry). It returns the `ForgeReady` the Forge stores are built from; those stores
    /// read `clock`, the process's own. Startup, the database-migrate command and tests call
    /// this; nothing calls `MigratorTrait::up` directly.
    ///
    /// It refuses, before anything changes, a history it cannot continue (see
    /// [`database_migration_lock_options`]). On SQLite the writer must be a single connection
    /// (Forge refuses another pool before touching it). Its success proves that no plaintext
    /// secret is left: a run stopped between the two steps leaves them staged, and the
    /// next run seals them before it returns.
    ///
    /// # Errors
    ///
    /// [`MigrateError::Migrations`] naming the failed step (its `operator_detail` carries the
    /// driver's message for the operator at startup), or [`MigrateError::SealStagedSecrets`].
    pub async fn run(
        database: &DatabaseConnection,
        clock: Clock,
        keys: &SecretKeys,
    ) -> Result<ForgeReady, MigrateError> {
        // TODO(AsterForge#874): register `crate::upgrade_preflight::UpgradePreflight` as the
        // product preflight, so the upgrade's refusals run before any entry changes anything.
        let ready = run_product_migrations::<Self>(
            database,
            forge_migrations(),
            &database_migration_lock_options(),
            clock,
        )
        .await?;
        seal_staged_secrets(database, keys)
            .await
            .map_err(MigrateError::SealStagedSecrets)?;
        Ok(ready)
    }
}

#[cfg(test)]
mod tests;
