//! Database-maintained indexes for texture text search (wardrobe display
//! name, tag name, uploader username and display name), as released.
//!
//! The indexes are pure derivatives the database keeps current; no service
//! writes to them, so no write path can leave them stale:
//!
//! - SQLite: FTS5 trigram tables, back-filled here and synchronized by
//!   `AFTER INSERT/DELETE/UPDATE` triggers.
//! - PostgreSQL: `pg_trgm` GIN indexes, which accelerate `ILIKE '%q%'`.
//! - MySQL: ngram `FULLTEXT` indexes, created with stopwords disabled. The
//!   ngram parser drops every token that *contains* a stopword, and the
//!   default InnoDB list holds `a` and `i`, so with it most Latin-script
//!   names would lose most of their bigrams. The stopword setting is fixed
//!   per table when its first `FULLTEXT` index is created.
//!
//! Visibility and moderation filtering stay in the query layer; the indexes
//! only narrow candidates. Reversible: `down` drops the indexes, FTS tables
//! and triggers (the PostgreSQL extension stays installed, other schemas may
//! use it).

use aster_forge_db::ExecuteSql;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::DatabaseBackend;

use crate::texture_search::{POSTGRES_TRIGRAM_EXTENSION, SearchIndex, SqliteSearchTable};

// What this migration created, frozen with it: a released migration's objects never follow the
// application's current search objects (`crate::texture_search`). The account adoption
// (`m20261211_000004_reshape_users`) drops the username search and moves the display name
// search to `account_profiles`.

/// Wardrobe display names.
const SQLITE_WARDROBE_DISPLAY_NAME: SqliteSearchTable = SqliteSearchTable {
    virtual_table: "wardrobe_items_search_fts",
    source_table: "wardrobe_items",
    columns: &["display_name"],
    insert_trigger: "trg_wardrobe_items_search_fts_ai",
    delete_trigger: "trg_wardrobe_items_search_fts_ad",
    update_trigger: "trg_wardrobe_items_search_fts_au",
};

/// Texture library tag names.
const SQLITE_TEXTURE_TAG_NAME: SqliteSearchTable = SqliteSearchTable {
    virtual_table: "minecraft_texture_tags_search_fts",
    source_table: "minecraft_texture_tags",
    columns: &["name"],
    insert_trigger: "trg_minecraft_texture_tags_search_fts_ai",
    delete_trigger: "trg_minecraft_texture_tags_search_fts_ad",
    update_trigger: "trg_minecraft_texture_tags_search_fts_au",
};

/// Account usernames (the uploader's login name).
const SQLITE_USER_USERNAME: SqliteSearchTable = SqliteSearchTable {
    virtual_table: "users_search_fts",
    source_table: "users",
    columns: &["username"],
    insert_trigger: "trg_users_search_fts_ai",
    delete_trigger: "trg_users_search_fts_ad",
    update_trigger: "trg_users_search_fts_au",
};

/// Every SQLite FTS table this migration created.
const SQLITE_SEARCH_TABLES: [SqliteSearchTable; 3] = [
    SQLITE_WARDROBE_DISPLAY_NAME,
    SQLITE_TEXTURE_TAG_NAME,
    SQLITE_USER_USERNAME,
];

/// Every PostgreSQL `pg_trgm` GIN index this migration created.
const POSTGRES_TRIGRAM_INDEXES: [SearchIndex; 4] = [
    SearchIndex {
        name: "idx_wardrobe_items_display_name_trgm",
        table: "wardrobe_items",
        column: "display_name",
    },
    SearchIndex {
        name: "idx_minecraft_texture_tags_name_trgm",
        table: "minecraft_texture_tags",
        column: "name",
    },
    SearchIndex {
        name: "idx_users_username_trgm",
        table: "users",
        column: "username",
    },
    SearchIndex {
        name: "idx_user_profiles_display_name_trgm",
        table: "user_profiles",
        column: "display_name",
    },
];

/// Every MySQL ngram `FULLTEXT` index this migration created.
const MYSQL_FULLTEXT_INDEXES: [SearchIndex; 4] = [
    SearchIndex {
        name: "ftx_wardrobe_items_display_name",
        table: "wardrobe_items",
        column: "display_name",
    },
    SearchIndex {
        name: "ftx_minecraft_texture_tags_name",
        table: "minecraft_texture_tags",
        column: "name",
    },
    SearchIndex {
        name: "ftx_users_username",
        table: "users",
        column: "username",
    },
    SearchIndex {
        name: "ftx_user_profiles_display_name",
        table: "user_profiles",
        column: "display_name",
    },
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        match manager.get_database_backend() {
            DatabaseBackend::Sqlite => {
                aster_forge_db_migration::create_sqlite_fts(
                    manager,
                    &SQLITE_SEARCH_TABLES.map(|table| table.fts_config()),
                )
                .await?;
            }
            DatabaseBackend::Postgres => {
                aster_forge_db_migration::ensure_postgres_extension(
                    manager,
                    POSTGRES_TRIGRAM_EXTENSION,
                )
                .await?;
                for index in POSTGRES_TRIGRAM_INDEXES {
                    manager
                        .create_index(aster_forge_db_migration::postgres_trigram_index(
                            index.name,
                            index.table,
                            index.column,
                        ))
                        .await?;
                }
            }
            DatabaseBackend::MySql => {
                let db = manager.get_connection();
                db.execute_sql("SET SESSION innodb_ft_enable_stopword = OFF")
                    .await?;
                let created = create_mysql_fulltext_indexes(manager).await;
                // MySQL migrations run on a dedicated session, but restore the
                // default anyway so nothing after this step inherits it.
                let restored = db
                    .execute_sql("SET SESSION innodb_ft_enable_stopword = ON")
                    .await;
                created?;
                restored?;
            }
            _ => {}
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        match manager.get_database_backend() {
            DatabaseBackend::Sqlite => {
                aster_forge_db_migration::drop_sqlite_fts(
                    manager,
                    &SQLITE_SEARCH_TABLES.map(|table| table.fts_config()),
                )
                .await?;
            }
            DatabaseBackend::Postgres => {
                for index in POSTGRES_TRIGRAM_INDEXES {
                    manager
                        .drop_index(aster_forge_db_migration::postgres_drop_index(index.name))
                        .await?;
                }
            }
            DatabaseBackend::MySql => {
                for index in MYSQL_FULLTEXT_INDEXES {
                    if manager.has_index(index.table, index.name).await? {
                        manager
                            .drop_index(
                                Index::drop()
                                    .name(index.name)
                                    .table(Alias::new(index.table))
                                    .to_owned(),
                            )
                            .await?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// MySQL commits each DDL statement on its own, so a failed run may resume
/// with some indexes already present.
async fn create_mysql_fulltext_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for index in MYSQL_FULLTEXT_INDEXES {
        if manager.has_index(index.table, index.name).await? {
            continue;
        }
        let sql = aster_forge_db_migration::mysql_fulltext_index_sql(
            index.name,
            index.table,
            &[index.column],
        )?;
        manager.get_connection().execute_sql(&sql).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
