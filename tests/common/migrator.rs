//! Stepping the product migrator through historical prefixes, for upgrade and rollback tests.
//!
//! Products migrate only through `run_product_migrations` (the clippy contract refuses the
//! sea-orm migrator), which always migrates to the head. A test that seeds an older schema or
//! checks a down migration steps the migrator itself, through these two calls only.

use aster_yggdrasil_migration::{Migrator, MigratorTrait};
use sea_orm::{DatabaseConnection, DbErr};

/// Applies the next `steps` pending product migrations (sea-orm counts pending migrations, not
/// positions).
#[expect(
    clippy::disallowed_methods,
    reason = "seeds a historical schema by stepping the product migrator; run_product_migrations only migrates to the head"
)]
pub async fn migrate_through(db: &DatabaseConnection, steps: u32) -> Result<(), DbErr> {
    Migrator::up(db, Some(steps)).await
}

/// Rolls back the last `steps` applied product migrations.
#[expect(
    clippy::disallowed_methods,
    reason = "checks the product's down migrations; run_product_migrations never rolls back"
)]
pub async fn roll_back(db: &DatabaseConnection, steps: u32) -> Result<(), DbErr> {
    Migrator::down(db, Some(steps)).await
}
