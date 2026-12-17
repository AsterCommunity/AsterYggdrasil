//! Runtime lease table for multi-instance singleton components.
//!
//! TODO(1.0): creates the pre-Forge table through Forge's frozen `legacy` builders only for the
//! Forge import to drop it; remove when the migration history is squashed into a baseline that
//! starts after the Forge adoption (planned for 0.1.0).

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(aster_forge_runtime::legacy::create_runtime_leases_table(
                manager.get_database_backend(),
            ))
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(aster_forge_runtime::legacy::drop_runtime_leases_table())
            .await
    }
}
