//! User groups with per-group Minecraft profile and texture quotas (#238).
//!
//! Every account belongs to exactly one group; `account_profiles.user_group_id` is nullable and
//! `NULL` means the default group. A single default group is seeded with both quotas `0`
//! (unlimited), so existing installations keep their current behaviour until an administrator
//! sets limits. Deleting a non-default group clears its members back to `NULL` in the service;
//! the default group cannot be deleted.

use aster_forge_db_migration::ddl;
use sea_orm_migration::prelude::*;

const DEFAULT_NAME_KEY_INDEX: &str = "idx_user_groups_name_key_unique";
const USER_GROUP_INDEX: &str = "idx_account_profiles_user_group_id";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(UserGroups::Table)
                    .if_not_exists()
                    .col(big_integer_pk(UserGroups::Id))
                    .col(ddl::short_text("name", 64).not_null())
                    .col(ddl::name_key("name_key").not_null())
                    .col(
                        ColumnDef::new(UserGroups::MaxProfiles)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(UserGroups::MaxTextures)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(UserGroups::IsDefault)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(utc_timestamp(manager, UserGroups::CreatedAt).not_null())
                    .col(utc_timestamp(manager, UserGroups::UpdatedAt).not_null())
                    .index(
                        Index::create()
                            .name(DEFAULT_NAME_KEY_INDEX)
                            .col(UserGroups::NameKey)
                            .unique(),
                    )
                    .to_owned(),
            )
            .await?;
        if !manager
            .has_column("account_profiles", "user_group_id")
            .await?
        {
            manager
                .alter_table(
                    Table::alter()
                        .table(AccountProfiles::Table)
                        .add_column(
                            ColumnDef::new(AccountProfiles::UserGroupId)
                                .big_integer()
                                .null(),
                        )
                        .to_owned(),
                )
                .await?;
        }
        if !manager
            .has_index("account_profiles", USER_GROUP_INDEX)
            .await?
        {
            manager
                .create_index(
                    Index::create()
                        .name(USER_GROUP_INDEX)
                        .table(AccountProfiles::Table)
                        .col(AccountProfiles::UserGroupId)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager
            .has_index("account_profiles", USER_GROUP_INDEX)
            .await?
        {
            manager
                .drop_index(
                    Index::drop()
                        .name(USER_GROUP_INDEX)
                        .table(AccountProfiles::Table)
                        .to_owned(),
                )
                .await?;
        }
        if manager
            .has_column("account_profiles", "user_group_id")
            .await?
        {
            manager
                .alter_table(
                    Table::alter()
                        .table(AccountProfiles::Table)
                        .drop_column(AccountProfiles::UserGroupId)
                        .to_owned(),
                )
                .await?;
        }
        manager
            .drop_table(
                Table::drop()
                    .table(UserGroups::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await
    }
}

fn big_integer_pk<T: IntoIden>(column: T) -> ColumnDef {
    let mut column = ColumnDef::new(column);
    column
        .big_integer()
        .not_null()
        .auto_increment()
        .primary_key();
    column
}

fn utc_timestamp<T: IntoIden>(manager: &SchemaManager<'_>, column: T) -> ColumnDef {
    crate::time::utc_date_time_column(manager, column)
}

#[derive(DeriveIden)]
enum UserGroups {
    Table,
    Id,
    NameKey,
    MaxProfiles,
    MaxTextures,
    IsDefault,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum AccountProfiles {
    Table,
    UserGroupId,
}

#[cfg(test)]
mod tests;
