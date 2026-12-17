//! Player names become unique ignoring letter case on every database (#174).
//!
//! `minecraft_profiles.name_key` holds Forge's key of the name (`NameKey`, 16 bytes), written for
//! every existing row by `NameKeyColumns::fill` ([`crate::player_names`]) in its one locked
//! transaction, and a unique index on it refuses a second profile whose name differs only in
//! letter case. The displayed name keeps the player's spelling.
//!
//! Colliding names refuse the upgrade, listing every group, and nothing is renamed: the upgrade
//! preflight ([`crate::upgrade_preflight`]) checks them before any migration of the release, and
//! this migration checks again first (the second line), before any DDL of its own; `fill` checks
//! a third time under its locks.
//!
//! The name's own unique index stays: it refuses nothing the key index allows (player names are
//! ASCII, and two names it calls equal differ at most in letter case, so they share a key). On
//! MySQL the name column is made byte-exact last (`ByteExactColumns`, `utf8mb4_0900_bin`), as on
//! the other databases: letter case is the key's business only.
//!
//! The key column is `NOT NULL` on PostgreSQL and MySQL. SQLite cannot add that to an existing
//! column without rebuilding the table, so two triggers refuse a row without a key there instead.
//!
//! Resumable: on MySQL each DDL statement commits on its own, so a failed run may leave the
//! column, its keys, the `NOT NULL` or the index behind. Every step is skipped when done or safe
//! to repeat (`fill` writes only the keys that differ).
//!
//! Irreversible: `down` refuses.

use aster_forge_db::ExecuteSql as _;
use aster_forge_db_migration::{ByteExactColumns, ddl};
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseBackend;

use crate::player_names::{self, RefusedAt, TABLE};
use crate::upgrade_preflight::check_player_name_collisions;

const NAME_KEY: &str = "name_key";
const NAME_KEY_UNIQUE: &str = "idx_minecraft_profiles_name_key_unique";
const SQLITE_TRIGGERS: [(&str, &str); 2] = [
    ("minecraft_profiles_name_key_required_insert", "INSERT"),
    (
        "minecraft_profiles_name_key_required_update",
        "UPDATE OF name_key",
    ),
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        check_player_name_collisions(manager)
            .await
            .map_err(|error| player_names::migration_error(error, RefusedAt::Migration))?;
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
            .map_err(|error| player_names::migration_error(error, RefusedAt::Migration))?;
        require_keys(manager).await?;
        if !manager.has_index(TABLE, NAME_KEY_UNIQUE).await? {
            manager
                .create_index(
                    Index::create()
                        .name(NAME_KEY_UNIQUE)
                        .table(MinecraftProfiles::Table)
                        .col(MinecraftProfiles::NameKey)
                        .unique()
                        .to_owned(),
                )
                .await?;
        }
        ByteExactColumns::new()
            .table(TABLE, &["name"])
            .prepare(manager)
            .await?
            .apply(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "player name keys are irreversible; restore a pre-upgrade backup".to_owned(),
        ))
    }
}

/// Makes a key required: `NOT NULL` on PostgreSQL and MySQL (repeating it changes nothing),
/// triggers on SQLite (`IF NOT EXISTS`).
async fn require_keys(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if manager.get_database_backend() != DatabaseBackend::Sqlite {
        return manager
            .alter_table(
                Table::alter()
                    .table(MinecraftProfiles::Table)
                    .modify_column(ddl::name_key(NAME_KEY).not_null())
                    .to_owned(),
            )
            .await;
    }
    // Handwritten SQL: sea-query has no trigger statements.
    for (trigger, event) in SQLITE_TRIGGERS {
        manager
            .get_connection()
            .execute_sql(&format!(
                "CREATE TRIGGER IF NOT EXISTS {trigger} BEFORE {event} ON {TABLE} \
                 WHEN NEW.{NAME_KEY} IS NULL \
                 BEGIN SELECT RAISE(ABORT, '{TABLE}.{NAME_KEY} is required'); END"
            ))
            .await?;
    }
    Ok(())
}

#[derive(DeriveIden)]
enum MinecraftProfiles {
    Table,
    NameKey,
}
