//! Turns the legacy `users` table into Yggdrasil's one per-account table, `account_profiles`
//! (Forge's `ACCOUNT_PROFILES_TABLE`), after the account import copied the account columns into
//! `aster_forge_auth_accounts` (AsterForge#230, 2026-12-03: each product keeps exactly one
//! per-account table).
//!
//! 1. The username search goes: SQLite's `users_search_fts` with its `trg_users_search_fts_*`
//!    triggers (which also name `users.username`, and which the SQLite rebuild refuses), the
//!    PostgreSQL trigram index and the MySQL `FULLTEXT` index on `users.username`. The username
//!    lives in Forge's account table now, and a search over it is Forge's
//!    (`AccountFilter { search: AccountSearch::username(..) }.restrict(column)`); the product
//!    keeps no copy of it.
//! 2. The `user_profiles` columns (`display_name`, `avatar_source`, `avatar_key`,
//!    `avatar_version`) are added to `users` with their old lengths and defaults (text columns
//!    through Forge's `ddl::short_text`), filled from
//!    `user_profiles`, and `user_profiles` is dropped. Its own `created_at`/`updated_at` go; the
//!    account row's stay.
//! 3. Forge's `AccountImport::reshape` drops the columns the account table took over (`username`,
//!    `email`, `password_hash`, `status`, `must_change_password`, `session_version`,
//!    `email_verified_at`, `pending_email`, `public_uuid`), makes `id` a key to the account
//!    table (`ON DELETE RESTRICT`) without a counter of its own, and renames the table to
//!    `account_profiles`. The keys of Yggdrasil's tables to `users.id` follow the rename on every
//!    backend. `role`, `created_at` and `updated_at` stay.
//! 4. The display name search is created again on `account_profiles`: a PostgreSQL trigram
//!    index and a MySQL ngram `FULLTEXT` index (none on SQLite, as before).
//!
//! Every step is judged from the catalog, so a rerun after a crash between statements (MySQL
//! commits each DDL statement) continues where it stopped. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the adoption of Forge's account table; remove when the history is squashed
//! into a baseline that starts after the adoption (0.1.0).

use aster_forge_auth::ACCOUNT_PROFILES_TABLE;
use aster_forge_db::ExecuteSql as _;
use aster_forge_db_migration::{SqliteFtsConfig, ddl};
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseBackend;

use crate::legacy_users::{self, USERS};

/// The legacy profile table, folded into `users`.
const USER_PROFILES: &str = "user_profiles";

/// The SQLite username search, as `m20261201_000001_texture_search_indexes` created it.
const SQLITE_USERNAME_SEARCH: SqliteFtsConfig<'static> = SqliteFtsConfig {
    virtual_table: "users_search_fts",
    source_table: USERS,
    columns: &["username"],
    insert_trigger: "trg_users_search_fts_ai",
    delete_trigger: "trg_users_search_fts_ad",
    update_trigger: "trg_users_search_fts_au",
};

/// The PostgreSQL username trigram index.
const POSTGRES_USERNAME_SEARCH: &str = "idx_users_username_trgm";
/// The MySQL username `FULLTEXT` index.
const MYSQL_USERNAME_SEARCH: &str = "ftx_users_username";

/// The PostgreSQL display name trigram index on the profile table.
pub(crate) const POSTGRES_DISPLAY_NAME_SEARCH: &str = "idx_account_profiles_display_name_trgm";
/// The MySQL display name `FULLTEXT` index on the profile table.
pub(crate) const MYSQL_DISPLAY_NAME_SEARCH: &str = "ftx_account_profiles_display_name";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.has_table(USERS).await? {
            drop_username_search(manager).await?;
            fold_user_profiles(manager).await?;
        }
        legacy_users::import().reshape(manager).await?;
        create_display_name_search(manager).await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "reshaping users into account_profiles is irreversible; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}

/// Step 1: the username search objects, each if present.
pub(crate) async fn drop_username_search(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    match manager.get_database_backend() {
        DatabaseBackend::Sqlite => {
            aster_forge_db_migration::drop_sqlite_fts(manager, &[SQLITE_USERNAME_SEARCH]).await
        }
        DatabaseBackend::Postgres => {
            manager
                .drop_index(aster_forge_db_migration::postgres_drop_index(
                    POSTGRES_USERNAME_SEARCH,
                ))
                .await
        }
        DatabaseBackend::MySql => {
            if manager.has_index(USERS, MYSQL_USERNAME_SEARCH).await? {
                manager
                    .drop_index(
                        Index::drop()
                            .name(MYSQL_USERNAME_SEARCH)
                            .table(Alias::new(USERS))
                            .to_owned(),
                    )
                    .await?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Step 2: the profile columns into `users`, filled, and `user_profiles` dropped.
pub(crate) async fn fold_user_profiles(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    // Forge's size classes (#713): these columns are only searched, never compared as keys, so
    // they keep the default collation: `ddl::short_text` of the length `user_profiles` gave
    // them, not `ddl::binary_key`.
    for column in [
        ddl::short_text("display_name", 128).null().to_owned(),
        ddl::short_text("avatar_source", 32)
            .not_null()
            .default("none")
            .to_owned(),
        ddl::short_text("avatar_key", 255).null().to_owned(),
        ColumnDef::new(Alias::new("avatar_version"))
            .integer()
            .not_null()
            .default(0)
            .to_owned(),
    ] {
        if !manager.has_column(USERS, &column.get_column_name()).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(USERS))
                        .add_column(column)
                        .to_owned(),
                )
                .await?;
        }
    }
    if !manager.has_table(USER_PROFILES).await? {
        return Ok(());
    }
    let from_profile = |column: &str| {
        format!("(SELECT p.{column} FROM {USER_PROFILES} p WHERE p.user_id = {USERS}.id)")
    };
    manager
        .get_connection()
        .execute_sql(&format!(
            "UPDATE {USERS} SET display_name = {}, avatar_source = {}, avatar_key = {}, \
             avatar_version = {} WHERE id IN (SELECT user_id FROM {USER_PROFILES})",
            from_profile("display_name"),
            from_profile("avatar_source"),
            from_profile("avatar_key"),
            from_profile("avatar_version"),
        ))
        .await?;
    manager
        .drop_table(
            Table::drop()
                .table(Alias::new(USER_PROFILES))
                .if_exists()
                .to_owned(),
        )
        .await
}

/// Step 4: the display name search on the profile table, if missing.
async fn create_display_name_search(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    match manager.get_database_backend() {
        DatabaseBackend::Postgres => {
            manager
                .create_index(aster_forge_db_migration::postgres_trigram_index(
                    POSTGRES_DISPLAY_NAME_SEARCH,
                    ACCOUNT_PROFILES_TABLE,
                    "display_name",
                ))
                .await
        }
        DatabaseBackend::MySql => {
            if manager
                .has_index(ACCOUNT_PROFILES_TABLE, MYSQL_DISPLAY_NAME_SEARCH)
                .await?
            {
                return Ok(());
            }
            let sql = aster_forge_db_migration::mysql_fulltext_index_sql(
                MYSQL_DISPLAY_NAME_SEARCH,
                ACCOUNT_PROFILES_TABLE,
                &["display_name"],
            )?;
            let db = manager.get_connection();
            // As `m20261201_000001_texture_search_indexes`: the ngram parser drops every token
            // that contains a stopword, so the index is built without them.
            db.execute_sql("SET SESSION innodb_ft_enable_stopword = OFF")
                .await?;
            let created = db.execute_sql(&sql).await;
            let restored = db
                .execute_sql("SET SESSION innodb_ft_enable_stopword = ON")
                .await;
            created?;
            restored?;
            Ok(())
        }
        DatabaseBackend::Sqlite | _ => Ok(()),
    }
}
