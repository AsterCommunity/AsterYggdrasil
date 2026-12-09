//! Player names become unique ignoring letter case on every database.
//!
//! `minecraft_profiles.name_key` holds Forge's key of the name (`NameKey`, 16 bytes), filled for
//! every existing row by `NameKeyColumns::fill` (`crate::player_names`), and a unique index on it
//! refuses a second profile whose name differs only in letter case. The displayed name keeps the
//! player's spelling.
//!
//! The name's own unique index (`idx_minecraft_profiles_name_unique`) stays. It was created as a
//! table constraint, which SQLite cannot drop without rebuilding the table, nor PostgreSQL with
//! `DROP INDEX`. It refuses nothing the key index allows: player names are ASCII, and two ASCII
//! names it calls equal (byte-equal on SQLite and PostgreSQL, equal under MySQL's
//! case-insensitive collation) differ at most in letter case, so they have one key.
//!
//! `m20261128_000001_require_canonical_logins` already refused the upgrade, before any schema
//! change, while two profiles shared a key; `fill` checks again under its locks. The key column is
//! `NOT NULL` on PostgreSQL and MySQL. SQLite cannot add that to an existing column without
//! rebuilding the table, so two triggers refuse a row without a key there instead.
//!
//! Resumable: on MySQL each DDL statement commits on its own, so a failed run may leave the
//! column, its keys or the `NOT NULL` behind. The key index is created last, so its presence
//! means a finished run; otherwise every step is skipped when done or safe to repeat.
//!
//! Reversible: `down` drops the triggers, the key index and the column.

use aster_forge_db::ExecuteSql;
use aster_forge_db_migration::ddl;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseBackend;

use crate::player_names;

const TABLE: &str = "minecraft_profiles";
const NAME_KEY: &str = "name_key";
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
        if manager.has_index(TABLE, NAME_KEY_UNIQUE).await? {
            return Ok(());
        }
        if !manager.has_column(TABLE, NAME_KEY).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(MinecraftProfiles::Table)
                        .add_column(ddl::name_key(NAME_KEY).null())
                        .to_owned(),
                )
                .await?;
        }
        player_names::columns()
            .fill(manager)
            .await
            .map_err(player_names::migration_error)?;
        let connection = manager.get_connection();
        match manager.get_database_backend() {
            DatabaseBackend::Sqlite => {
                connection
                    .execute_sql(&format!(
                        "CREATE TRIGGER IF NOT EXISTS {} BEFORE INSERT ON minecraft_profiles \
                         WHEN NEW.name_key IS NULL \
                         BEGIN SELECT RAISE(ABORT, 'minecraft_profiles.name_key is required'); END",
                        SQLITE_TRIGGERS[0]
                    ))
                    .await?;
                connection
                    .execute_sql(&format!(
                        "CREATE TRIGGER IF NOT EXISTS {} BEFORE UPDATE OF name_key ON \
                         minecraft_profiles WHEN NEW.name_key IS NULL \
                         BEGIN SELECT RAISE(ABORT, 'minecraft_profiles.name_key is required'); END",
                        SQLITE_TRIGGERS[1]
                    ))
                    .await?;
            }
            _ => {
                // Repeating it on a column that is already `NOT NULL` changes nothing.
                manager
                    .alter_table(
                        Table::alter()
                            .table(MinecraftProfiles::Table)
                            .modify_column(ddl::name_key(NAME_KEY).not_null())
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
