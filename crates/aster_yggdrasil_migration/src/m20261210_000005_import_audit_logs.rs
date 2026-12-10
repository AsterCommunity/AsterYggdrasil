//! Move the audit log into Forge's `aster_forge_audit_logs`.
//!
//! Every row keeps its id, action, actor, entity, details and timestamp;
//! Forge derives each row's idempotency key (`legacy:<id>`) and content
//! digest during the copy without altering the legacy table. The copy runs
//! in one transaction, is verified row for row, and the legacy `audit_logs`
//! table is dropped last.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        aster_forge_audit::legacy::import().run(manager).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the audit log import is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}
