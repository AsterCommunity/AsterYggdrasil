//! Drop the legacy `runtime_leases` table without importing it.
//!
//! A lease only names the instance currently running the background task
//! group, for at most its time to live. The upgrade stops every instance
//! first, so no holder survives it, and the runtime takes a fresh lease in
//! Forge's `aster_forge_runtime_leases` when it starts: importing an old
//! (expired) lease would only leave a row nobody renews.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        aster_forge_runtime::legacy::import()
            .discard(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the runtime lease table is gone; restore a pre-upgrade backup".to_owned(),
        ))
    }
}
