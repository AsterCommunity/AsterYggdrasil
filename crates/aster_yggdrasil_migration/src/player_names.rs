//! Player names are unique ignoring letter case, through Forge's name key, declared once for the
//! check that refuses colliding names ([`crate::upgrade_preflight`], and again
//! `m20261212_000003_player_name_keys` itself) and the fill that writes the keys, so the two
//! cannot disagree.
//!
//! Minecraft compares player names without case (`Steve` and `steve` are one player). Player names
//! are 3 to 16 ASCII letters, digits and underscores, for which Forge's folding is exactly ASCII
//! lowercase. One global scope: a name is unique across all profiles.

use aster_forge_db_migration::{NameKeyColumns, NameKeyColumnsError, NameKeyTable};
use sea_orm_migration::prelude::DbErr;

/// The profiles table, its name column and its key column.
pub(crate) const TABLE: &str = "minecraft_profiles";

/// The table, the name column and its key column.
pub(crate) fn columns() -> NameKeyColumns {
    NameKeyColumns::new().table(NameKeyTable::new(TABLE, "id", "name", "name_key"))
}

/// Where a refusal came from, which decides what the operator's database looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefusedAt {
    /// The upgrade preflight, before any migration of the release ran.
    Preflight,
    /// `m20261212_000003_player_name_keys`, the second line.
    Migration,
}

/// The migration error for `error`: Forge's report (every group, each row with its id and stored
/// name), and for a refusal how to fix the rows.
pub(crate) fn migration_error(error: NameKeyColumnsError, at: RefusedAt) -> DbErr {
    let refused = matches!(error, NameKeyColumnsError::Refused { .. });
    match DbErr::from(error) {
        DbErr::Migration(report) if refused => DbErr::Migration(format!(
            "{report}\n{FIX_LISTED_ROWS}\n{}",
            match at {
                RefusedAt::Preflight => REFUSED_IN_PREFLIGHT,
                RefusedAt::Migration => REFUSED_IN_MIGRATION,
            }
        )),
        other => other,
    }
}

/// How the operator fixes the rows a refusal lists, appended to Forge's report.
const FIX_LISTED_ROWS: &str = "Player names are unique ignoring letter case from this release \
on, and nothing is renamed automatically. Rename every profile of each listed group but one, by \
its id, then start the new release again: \
UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>; \
(3 to 16 ASCII letters, digits and '_', unique ignoring letter case)";

/// What a refusal before any migration left.
const REFUSED_IN_PREFLIGHT: &str = "Nothing was changed in the database. Run the UPDATE with a \
database client: this start may have added settings to config.toml that the previous release does \
not read.";

/// What a refusal by the migration itself left.
const REFUSED_IN_MIGRATION: &str = "Run the UPDATE with a database client, not with the previous \
release: migrations of this release may already be applied, and this start may have added settings \
to config.toml that the previous release does not read.";
