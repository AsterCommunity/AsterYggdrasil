//! Database-maintained indexes for texture text search (wardrobe display
//! name, tag name, uploader username and display name).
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

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend};

use crate::texture_search::{
    MYSQL_FULLTEXT_INDEXES, POSTGRES_TRIGRAM_EXTENSION, POSTGRES_TRIGRAM_INDEXES,
    SQLITE_SEARCH_TABLES,
};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        match manager.get_database_backend() {
            DatabaseBackend::Sqlite => {
                for table in SQLITE_SEARCH_TABLES {
                    let statements =
                        aster_forge_db_migration::sqlite_fts_up_statements(&table.fts_config())?;
                    aster_forge_db_migration::execute_sqlite_statements(
                        manager,
                        statements,
                        "create texture search FTS table",
                    )
                    .await?;
                }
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
                db.execute_unprepared("SET SESSION innodb_ft_enable_stopword = OFF")
                    .await?;
                let created = create_mysql_fulltext_indexes(manager).await;
                // MySQL migrations run on a dedicated session, but restore the
                // default anyway so nothing after this step inherits it.
                let restored = db
                    .execute_unprepared("SET SESSION innodb_ft_enable_stopword = ON")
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
                for table in SQLITE_SEARCH_TABLES {
                    let statements =
                        aster_forge_db_migration::sqlite_fts_down_statements(&table.fts_config())?;
                    aster_forge_db_migration::execute_sqlite_statements(
                        manager,
                        statements,
                        "drop texture search FTS table",
                    )
                    .await?;
                }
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
        manager.get_connection().execute_unprepared(&sql).await?;
    }
    Ok(())
}
