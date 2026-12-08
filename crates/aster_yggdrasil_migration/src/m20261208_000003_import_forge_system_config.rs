//! Imports the legacy `system_config` into Forge's `aster_forge_system_config`.
//!
//! The rows keep their ids; the legacy table is dropped last. On a new database the shipped
//! migrations create an empty legacy table and this drops it. Idempotent: a rerun finds no
//! legacy table. Irreversible: Forge owns the table from here on.
//!
//! TODO(1.0): imports the pre-Forge `system_config` table; remove when the migration history is
//! squashed into a baseline that starts after the Forge adoption (planned for 0.1.0).

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        aster_forge_config::legacy::import().run(manager).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the system config import into the Forge table cannot be reverted".to_owned(),
        ))
    }
}
