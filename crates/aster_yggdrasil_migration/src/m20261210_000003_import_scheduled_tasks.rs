//! Move the scheduled task catalog into Forge's `aster_forge_scheduled_tasks`.
//!
//! Each task keeps its id, name and next run; its namespace moves from the
//! legacy `aster_yggdrasil` to the product's reverse-DNS namespace
//! `com.astercosm.yggdrasil`, the one the runtime schedules under. Claims
//! held by a stopped instance are copied as they are: a claim expires on its
//! own, so it never blocks the first run after the upgrade. Then the legacy
//! `scheduled_tasks` table is dropped.

use aster_forge_tasks::legacy::NamespaceRename;
use aster_forge_utils::reverse_dns::ReverseDns;
use sea_orm_migration::prelude::*;

/// The legacy namespace of the product's scheduled tasks and its successor.
const NAMESPACE: NamespaceRename = NamespaceRename::new(
    "aster_yggdrasil",
    ReverseDns::new("com.astercosm.yggdrasil"),
);

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        aster_forge_tasks::legacy::import(&[NAMESPACE])
            .run(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the scheduled task import is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}
