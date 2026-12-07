//! Imports the legacy `scheduled_tasks` into Forge's `aster_forge_scheduled_tasks`, moving the
//! `aster_yggdrasil` namespace to `com.astercosm.yggdrasil`.
//!
//! The rows keep their ids; the legacy table is dropped last. On a new database the shipped
//! migrations create an empty legacy table and this drops it. Idempotent: a rerun finds no
//! legacy table. Irreversible: Forge owns the table from here on.

use aster_forge_tasks::legacy::NamespaceRename;
use aster_forge_utils::reverse_dns::ReverseDns;
use sea_orm_migration::prelude::*;

/// The legacy scheduled-task namespace and its reverse-DNS replacement.
const SCHEDULED_TASK_NAMESPACE: NamespaceRename = NamespaceRename::new(
    "aster_yggdrasil",
    ReverseDns::new("com.astercosm.yggdrasil"),
);

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        aster_forge_tasks::legacy::import(&[SCHEDULED_TASK_NAMESPACE])
            .run(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the scheduled task import into the Forge table cannot be reverted".to_owned(),
        ))
    }
}
