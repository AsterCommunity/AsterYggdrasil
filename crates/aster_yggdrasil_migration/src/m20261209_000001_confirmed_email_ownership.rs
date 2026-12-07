//! Email ownership is decided by the confirmed address only, and contact verification tokens
//! move to Forge.
//!
//! - `users.pending_email` loses its unique index: a pending email change reserves nothing. The
//!   column stays as a display of the address the owner last asked to change to; the address a
//!   confirmation writes lives only in the Forge verification token. The unique index on
//!   `users.email` is the single arbiter of ownership.
//! - `contact_verification_tokens` is dropped. Activation, password reset and email change links
//!   are Forge one-time verification tokens (`aster_forge_auth_verification_tokens`, migrated by
//!   Forge's own set) with their cooldowns; links sent before the upgrade stop working, and their
//!   owners request new ones.
//!
//! Irreversible: the dropped tokens cannot be restored.

use aster_forge_db_migration::drop_index_if_exists;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        drop_index_if_exists(manager.get_connection(), "users", "idx_users_pending_email").await?;
        manager
            .drop_table(
                Table::drop()
                    .table(ContactVerificationTokens::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "dropped contact verification tokens cannot be restored".to_owned(),
        ))
    }
}

#[derive(DeriveIden)]
enum ContactVerificationTokens {
    Table,
}
