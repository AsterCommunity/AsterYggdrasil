//! Move the runtime configuration into Forge's `aster_forge_system_config`.
//!
//! Every row is copied with its id, key, value and history columns
//! (`updated_by`, timestamps), so every value an administrator changed keeps
//! its key; then the legacy `system_config` table is dropped. Forge's import
//! checks the table shapes and key conflicts before anything changes, copies
//! in one transaction, verifies every legacy row arrived, and drops the legacy
//! table last. A fresh install's empty legacy table is just dropped.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        aster_forge_config::system::legacy::import()
            .run(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the system config import is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}
