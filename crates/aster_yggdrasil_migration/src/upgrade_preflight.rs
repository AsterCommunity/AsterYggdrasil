//! The upgrade's refusals, checked before any migration of the release runs, and reported
//! together.
//!
//! This release refuses to upgrade while usernames differ only in case
//! (`m20261211_000001_lowercase_usernames`) or player names do
//! (`m20261212_000003_player_name_keys`): nothing is renamed automatically. Both must refuse with
//! nothing changed on all three databases, and on MySQL DDL is not transactional, so the checks
//! run before Forge's entries and the product's migrations, under the migration lock, as Forge's
//! product preflight (AsterForge#874). Each guarded migration runs the same check again as its
//! second line.
//!
//! TODO(AsterForge#874): [`UpgradePreflight`] becomes the `ProductPreflight` that
//! `Migrator::run` registers; until Forge has the hook, only the second lines run.

use aster_forge_db_migration::NameKeyColumnsError;
use sea_orm_migration::prelude::*;

use crate::m20261211_000001_lowercase_usernames::{
    self as lowercase_usernames, LowercaseError, check_username_collisions,
    legacy_usernames_present,
};
use crate::m20261212_000003_player_name_keys as player_name_keys;
use crate::player_names::{self, RefusedAt};

/// The upgrade preflight of this release, in the shape of Forge's `ProductPreflight`
/// (AsterForge#874): read-only, under the migration lock, before any pending entry.
#[derive(Clone, Copy, Debug, Default)]
pub struct UpgradePreflight;

impl UpgradePreflight {
    /// Runs [`upgrade_preflight`] for the `pending` product migrations (their names).
    ///
    /// TODO(AsterForge#874): `impl ProductPreflight for UpgradePreflight` with Forge's executor
    /// and pending-migrations types.
    ///
    /// # Errors
    ///
    /// As [`upgrade_preflight`].
    pub async fn check(
        &self,
        manager: &SchemaManager<'_>,
        pending: &[String],
    ) -> Result<(), DbErr> {
        upgrade_preflight(manager, pending).await
    }
}

/// Checks every refusal of the release whose migration is still `pending` and reports every
/// conflict of both kinds in one error, changing nothing. A database that already ran a guarded
/// migration, or a fresh one without the tables yet, has nothing to check there.
///
/// # Errors
///
/// `DbErr::Migration` with the report of every refusal (each group with its rows), or the first
/// failed statement.
pub async fn upgrade_preflight(
    manager: &SchemaManager<'_>,
    pending: &[String],
) -> Result<(), DbErr> {
    let is_pending = |name: &str| pending.iter().any(|migration| migration == name);
    let usernames = if is_pending(lowercase_usernames::Migration.name())
        && legacy_usernames_present(manager).await?
    {
        check_username_collisions(manager.get_connection()).await
    } else {
        Ok(())
    };
    let player_names = if is_pending(player_name_keys::Migration.name())
        && manager.has_table(player_names::TABLE).await?
    {
        check_player_name_collisions(manager).await
    } else {
        Ok(())
    };
    combine(usernames, player_names)
}

/// Refuses, with every group, while player names differ only in letter case (by Forge's name key,
/// the folding the fill writes); reads only. The upgrade preflight and
/// `m20261212_000003_player_name_keys` call it.
///
/// # Errors
///
/// [`NameKeyColumnsError::Refused`] listing every group, or why the check could not run.
pub(crate) async fn check_player_name_collisions(
    manager: &SchemaManager<'_>,
) -> Result<(), NameKeyColumnsError> {
    player_names::columns().check(manager).await
}

/// One error for both checks: a check that could not run first, else every refusal's report.
fn combine(
    usernames: Result<(), LowercaseError>,
    player_names: Result<(), NameKeyColumnsError>,
) -> Result<(), DbErr> {
    let usernames_failed = matches!(usernames, Err(LowercaseError::Database(_)));
    let player_names_failed = matches!(
        player_names,
        Err(ref error) if !matches!(error, NameKeyColumnsError::Refused { .. })
    );
    let usernames = usernames.map_err(DbErr::from);
    let player_names =
        player_names.map_err(|error| player_names::migration_error(error, RefusedAt::Preflight));
    match (usernames, player_names) {
        (Err(error), _) if usernames_failed => Err(error),
        (_, Err(error)) if player_names_failed => Err(error),
        (Ok(()), Ok(())) => Ok(()),
        (Err(usernames), Err(player_names)) => Err(DbErr::Migration(format!(
            "{}\n\n{}",
            report(usernames),
            report(player_names)
        ))),
        (Err(refusal), Ok(())) | (Ok(()), Err(refusal)) => Err(refusal),
    }
}

/// A refusal's report: the text a refusal's `DbErr::Migration` carries.
fn report(refusal: DbErr) -> String {
    match refusal {
        DbErr::Migration(report) => report,
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;
