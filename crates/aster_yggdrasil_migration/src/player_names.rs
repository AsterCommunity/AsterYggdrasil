//! Player names are unique ignoring letter case, through Forge's name key, declared once for the
//! check that refuses colliding names ([`crate::upgrade_preflight`]) and the fill that writes the
//! keys (`m20261212_000003_player_name_keys`), so the two cannot disagree.
//!
//! Minecraft compares player names without case (`Steve` and `steve` are one player). Player names
//! are 3 to 16 ASCII letters, digits and underscores, for which Forge's folding is exactly ASCII
//! lowercase. One global scope: a name is unique across all profiles.

use aster_forge_db_migration::{
    NameKeyColumns, NameKeyRefusal, NameKeyTable, RefusalReport, RefusedCheck,
};

use crate::upgrade_preflight::WITH_A_DATABASE_CLIENT;

/// The profiles table, its name column and its key column.
pub(crate) const TABLE: &str = "minecraft_profiles";

/// The table, the name column and its key column.
pub(crate) fn columns() -> NameKeyColumns {
    NameKeyColumns::new().table(NameKeyTable::new(TABLE, "id", "name", "name_key"))
}

/// Player names that differ only in letter case. `Display` and `Debug` hold no name.
#[derive(Debug, thiserror::Error)]
#[error("player names are unique ignoring letter case from this release on: {0}")]
pub(crate) struct PlayerNameCollisions(pub(crate) NameKeyRefusal);

/// Forge's report (every group, each row with its id and stored name), then how to fix the rows.
impl RefusedCheck for PlayerNameCollisions {
    fn report(&self) -> RefusalReport {
        RefusalReport::new(format!(
            "{}\nPlayer names are unique ignoring letter case from this release on, and nothing \
             is renamed automatically. Rename every profile of each listed group but one, by its \
             id, then start the upgrade again: \
             UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>; \
             (3 to 16 ASCII letters, digits and '_', unique ignoring letter case). \
             {WITH_A_DATABASE_CLIENT}",
            self.0.report().into_string()
        ))
    }
}
