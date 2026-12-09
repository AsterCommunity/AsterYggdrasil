//! Player names are unique ignoring letter case, through Forge's name key, declared once for the
//! preflight that checks them (`m20261128_000001_require_canonical_logins`) and the migration that
//! fills the key (`m20261209_000003_player_name_keys`), so the two cannot disagree.
//!
//! Minecraft compares player names without case (`Steve` and `steve` are one player). Player names
//! are 3 to 16 ASCII letters, digits and underscores, for which Forge's folding is exactly ASCII
//! lowercase. One global scope: a name is unique across all profiles.

use aster_forge_db_migration::{NameKeyColumns, NameKeyTable};

/// The table, the name column and its key column.
pub(crate) fn columns() -> NameKeyColumns {
    NameKeyColumns::new().table(NameKeyTable::new(
        "minecraft_profiles",
        "id",
        "name",
        "name_key",
    ))
}

/// The migration error for `error`: Forge's report, and for a refusal how to fix the rows.
pub(crate) fn migration_error(
    error: aster_forge_db_migration::NameKeyColumnsError,
) -> sea_orm_migration::prelude::DbErr {
    use aster_forge_db_migration::NameKeyColumnsError;
    use sea_orm_migration::prelude::DbErr;
    let refused = matches!(error, NameKeyColumnsError::Refused { .. });
    match DbErr::from(error) {
        DbErr::Migration(report) if refused => {
            DbErr::Migration(format!("{report}{FIX_LISTED_ROWS}"))
        }
        other => other,
    }
}

/// How the operator fixes the rows a refusal lists, appended to Forge's report.
const FIX_LISTED_ROWS: &str = "\nRename all but one profile of every listed group, \
using its id, then start the new release again (on SQLite and PostgreSQL the old release still \
runs, so the admin panel works too): \
UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>; \
(3 to 16 ASCII letters, digits and '_', unique ignoring letter case)";
