//! Keep one ban reason and widen it to 1000 characters.
//!
//! `public_reason` duplicated `reason` as a second user-facing explanation and is
//! removed. `reason` itself becomes the concise text shown to administrators and
//! the affected user; `admin_note` stays the administrator-only field.
//!
//! `reason` widens from `varchar(128)` to `varchar(1000)` on MySQL and
//! PostgreSQL. SQLite does not enforce declared lengths, so there is nothing to
//! alter there.
//!
//! Irreversible: dropped `public_reason` values cannot be recovered, and
//! narrowing `reason` back could truncate stored text. Restore a pre-upgrade
//! backup instead.

use aster_forge_db_migration::ddl::short_text;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseBackend;

const TABLE: &str = "user_bans";
const PUBLIC_REASON: &str = "public_reason";
const REASON: &str = "reason";
const REASON_MAX_CHARS: u32 = 1000;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.has_column(TABLE, PUBLIC_REASON).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(UserBans::Table)
                        .drop_column(UserBans::PublicReason)
                        .to_owned(),
                )
                .await?;
        }
        if manager.get_database_backend() != DatabaseBackend::Sqlite {
            manager
                .alter_table(
                    Table::alter()
                        .table(UserBans::Table)
                        .modify_column(short_text(REASON, REASON_MAX_CHARS).not_null())
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "dropping user_bans.public_reason is irreversible and narrowing user_bans.reason can \
             truncate stored values; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}

#[derive(DeriveIden)]
enum UserBans {
    Table,
    PublicReason,
}

#[cfg(test)]
mod tests;
