//! The upgrade preflight of this release (Forge's product preflight): every refusal of rows the
//! pending migrations cannot take, checked under the migration lock before Forge's entries and the
//! product's migrations, and reported together. A refusal changes nothing on any database, MySQL
//! included, whose DDL is not transactional.
//!
//! This release refuses while usernames differ only in case
//! (`m20261211_000001_lowercase_usernames`) or player names do
//! (`m20261212_000003_player_name_keys`): nothing is renamed automatically. A check runs while the
//! migration it guards is pending and the one that created its table is not: a fresh database has
//! nothing to check.

use aster_forge_db_migration::{
    PendingProductMigrations, PreflightConnection, PreflightFuture, PreflightRefusal,
    ProductContext,
};
use sea_orm_migration::MigrationName as _;

use crate::m20261211_000001_lowercase_usernames::{
    self as lowercase_usernames, UsernameCollisions,
};
use crate::player_names::{self, PlayerNameCollisions};
use crate::{
    m20260606_000001_foundation_schema as foundation,
    m20260615_000001_yggdrasil_profiles as player_profiles,
    m20261212_000003_player_name_keys as player_name_keys,
};

/// How the operator applies the `UPDATE` a refusal gives.
pub(crate) const WITH_A_DATABASE_CLIENT: &str = "Use a database client, not the previous release: \
this start may have added settings to config.toml that it does not read.";

/// Runs every check of the release whose migration is pending and refuses with all they found.
pub(crate) fn refusals<'a>(
    db: PreflightConnection<'a>,
    pending: &'a PendingProductMigrations,
    _context: &'a ProductContext,
) -> PreflightFuture<'a> {
    Box::pin(async move {
        let mut refusal = PreflightRefusal::new();
        if pending.contains(lowercase_usernames::Migration.name())
            && !pending.contains(foundation::Migration.name())
        {
            let rows = db
                .query_all(lowercase_usernames::collisions_statement(db.backend()))
                .await?;
            if let Some(refused) = UsernameCollisions::of(&rows)? {
                refusal.push(refused);
            }
        }
        if pending.contains(player_name_keys::Migration.name())
            && !pending.contains(player_profiles::Migration.name())
            && let Some(refused) = player_names::columns().check(&db).await?
        {
            refusal.push(PlayerNameCollisions(refused));
        }
        refusal.finish()
    })
}
