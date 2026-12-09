//! Player names become unique ignoring letter case on every database.
//!
//! `minecraft_profiles.name_key` holds Forge's key of the name (`NameKey`, 16 bytes), filled for
//! every existing row by `NameKeyColumns::fill` (`crate::player_names`), and a unique index on it
//! refuses a second profile whose name differs only in letter case. The displayed name keeps the
//! player's spelling, and its old unique index stays: equal names have equal keys, so it never
//! refuses anything the key index allows.
//!
//! `m20261128_000001_require_canonical_logins` already refused the upgrade, before any schema
//! change, while two profiles shared a key; `fill` checks again under its locks. The key column is
//! `NOT NULL` on PostgreSQL and MySQL. SQLite cannot add that to an existing column without
//! rebuilding the table, so two triggers refuse a row without a key there instead.
//!
//! Reversible: `down` drops the triggers, the index and the column.

use aster_forge_db::ExecuteSql;
use aster_forge_db_migration::ddl;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseBackend;

use crate::player_names;

const NAME_KEY_UNIQUE: &str = "idx_minecraft_profiles_name_key_unique";
const SQLITE_TRIGGERS: [&str; 2] = [
    "minecraft_profiles_name_key_required_insert",
    "minecraft_profiles_name_key_required_update",
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(MinecraftProfiles::Table)
                    .add_column(ddl::name_key("name_key").null())
                    .to_owned(),
            )
            .await?;
        player_names::columns()
            .fill(manager)
            .await
            .map_err(player_names::migration_error)?;
        let connection = manager.get_connection();
        match manager.get_database_backend() {
            DatabaseBackend::Sqlite => {
                connection
                    .execute_sql(&format!(
                        "CREATE TRIGGER {} BEFORE INSERT ON minecraft_profiles \
                         WHEN NEW.name_key IS NULL \
                         BEGIN SELECT RAISE(ABORT, 'minecraft_profiles.name_key is required'); END",
                        SQLITE_TRIGGERS[0]
                    ))
                    .await?;
                connection
                    .execute_sql(&format!(
                        "CREATE TRIGGER {} BEFORE UPDATE OF name_key ON minecraft_profiles \
                         WHEN NEW.name_key IS NULL \
                         BEGIN SELECT RAISE(ABORT, 'minecraft_profiles.name_key is required'); END",
                        SQLITE_TRIGGERS[1]
                    ))
                    .await?;
            }
            _ => {
                manager
                    .alter_table(
                        Table::alter()
                            .table(MinecraftProfiles::Table)
                            .modify_column(ddl::name_key("name_key").not_null())
                            .to_owned(),
                    )
                    .await?;
            }
        }
        manager
            .create_index(
                Index::create()
                    .name(NAME_KEY_UNIQUE)
                    .table(MinecraftProfiles::Table)
                    .col(MinecraftProfiles::NameKey)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.get_database_backend() == DatabaseBackend::Sqlite {
            for trigger in SQLITE_TRIGGERS {
                manager
                    .get_connection()
                    .execute_sql(&format!("DROP TRIGGER IF EXISTS {trigger}"))
                    .await?;
            }
        }
        manager
            .drop_index(
                Index::drop()
                    .name(NAME_KEY_UNIQUE)
                    .table(MinecraftProfiles::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(MinecraftProfiles::Table)
                    .drop_column(MinecraftProfiles::NameKey)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum MinecraftProfiles {
    Table,
    NameKey,
}
