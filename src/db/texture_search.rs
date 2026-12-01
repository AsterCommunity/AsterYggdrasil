//! Startup readiness of the texture search indexes.
//!
//! The indexes are created by migration `m20261201_000001_texture_search_indexes`
//! and maintained by the database (see `aster_yggdrasil_migration::texture_search`).
//! Search would still return correct rows without them on PostgreSQL and MySQL
//! (slowly), but SQLite queries the FTS tables directly and its triggers are the
//! only thing keeping them current, so a missing object is a broken schema:
//! startup refuses to continue instead of serving silently wrong or slow search.

use std::collections::BTreeSet;

use aster_yggdrasil_migration::texture_search::{
    MYSQL_FULLTEXT_INDEXES, POSTGRES_TRIGRAM_EXTENSION, POSTGRES_TRIGRAM_INDEXES,
    SQLITE_SEARCH_TABLES,
};
use sea_orm::{ConnectionTrait, DbBackend, Statement};

use crate::errors::{AsterError, MapAsterErr, Result};

const SQLITE_TRIGRAM_PROBE_TABLE: &str = "aster_yggdrasil_texture_search_probe_fts";

/// Verifies every texture search index object exists (and, on SQLite, that
/// FTS5 with the trigram tokenizer is available); errors with the missing
/// object names otherwise.
pub async fn ensure_texture_search_ready<C: ConnectionTrait>(db: &C) -> Result<()> {
    let backend = db.get_database_backend();
    let missing = match backend {
        DbBackend::Sqlite => {
            if let Some(error) = sqlite_trigram_probe_error(db).await? {
                return Err(AsterError::database_operation(format!(
                    "texture search requires SQLite FTS5 with the trigram tokenizer \
                     (sqlite_version={}): {error}",
                    scalar_string(db, backend, "SELECT sqlite_version()").await?
                )));
            }
            let expected = SQLITE_SEARCH_TABLES
                .iter()
                .flat_map(|table| table.objects())
                .collect::<Vec<_>>();
            let existing = existing_names(
                db,
                backend,
                &format!(
                    "SELECT name FROM sqlite_master WHERE name IN ({})",
                    quoted_list(&expected)
                ),
            )
            .await?;
            missing_names(&expected, &existing)
        }
        DbBackend::Postgres => {
            let mut expected = POSTGRES_TRIGRAM_INDEXES
                .iter()
                .map(|index| index.name)
                .collect::<Vec<_>>();
            let mut existing = existing_names(
                db,
                backend,
                &format!(
                    "SELECT indexname FROM pg_indexes \
                     WHERE schemaname = current_schema() AND indexname IN ({})",
                    quoted_list(&expected)
                ),
            )
            .await?;
            existing.extend(
                existing_names(
                    db,
                    backend,
                    &format!(
                        "SELECT extname FROM pg_extension WHERE extname = '{POSTGRES_TRIGRAM_EXTENSION}'"
                    ),
                )
                .await?,
            );
            expected.push(POSTGRES_TRIGRAM_EXTENSION);
            missing_names(&expected, &existing)
        }
        DbBackend::MySql => {
            let expected = MYSQL_FULLTEXT_INDEXES
                .iter()
                .map(|index| index.name)
                .collect::<Vec<_>>();
            let existing = existing_names(
                db,
                backend,
                &format!(
                    "SELECT DISTINCT index_name FROM information_schema.statistics \
                     WHERE table_schema = DATABASE() AND index_type = 'FULLTEXT' \
                       AND index_name IN ({})",
                    quoted_list(&expected)
                ),
            )
            .await?;
            missing_names(&expected, &existing)
        }
        _ => Vec::new(),
    };
    if missing.is_empty() {
        return Ok(());
    }
    Err(AsterError::database_operation(format!(
        "texture search indexes are missing on {backend:?}: {}; they are created by migration \
         m20261201_000001_texture_search_indexes and must not be dropped",
        missing.join(", ")
    )))
}

/// The configured names are compile-time identifiers (`[a-z0-9_]`), so quoting
/// them inline is safe and keeps one statement shape for every backend.
fn quoted_list(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn missing_names(expected: &[&str], existing: &BTreeSet<String>) -> Vec<String> {
    expected
        .iter()
        .filter(|name| !existing.contains(**name))
        .map(|name| (*name).to_string())
        .collect()
}

async fn existing_names<C: ConnectionTrait>(
    db: &C,
    backend: DbBackend,
    sql: &str,
) -> Result<BTreeSet<String>> {
    db.query_all_raw(Statement::from_string(backend, sql))
        .await
        .map_err(AsterError::from)?
        .into_iter()
        .map(|row| {
            row.try_get_by_index::<String>(0)
                .map_aster_err(AsterError::database_operation)
        })
        .collect()
}

async fn scalar_string<C: ConnectionTrait>(
    db: &C,
    backend: DbBackend,
    sql: &str,
) -> Result<String> {
    db.query_one_raw(Statement::from_string(backend, sql))
        .await
        .map_err(AsterError::from)?
        .ok_or_else(|| AsterError::database_operation("scalar query returned no row"))?
        .try_get_by_index::<String>(0)
        .map_aster_err(AsterError::database_operation)
}

/// Creates and drops a temporary trigram FTS table; returns the creation error
/// text when the linked SQLite lacks FTS5 or the trigram tokenizer.
async fn sqlite_trigram_probe_error<C: ConnectionTrait>(db: &C) -> Result<Option<String>> {
    let drop = format!("DROP TABLE IF EXISTS temp.{SQLITE_TRIGRAM_PROBE_TABLE}");
    db.execute_unprepared(&drop)
        .await
        .map_err(AsterError::from)?;
    let created = db
        .execute_unprepared(&format!(
            "CREATE VIRTUAL TABLE temp.{SQLITE_TRIGRAM_PROBE_TABLE} \
             USING fts5(name, tokenize='trigram')"
        ))
        .await;
    db.execute_unprepared(&drop)
        .await
        .map_err(AsterError::from)?;
    Ok(created.err().map(|error| error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::ensure_texture_search_ready;
    use crate::runtime::test_support::connect_in_memory;
    use aster_yggdrasil_migration::texture_search::SQLITE_SEARCH_TABLES;
    use sea_orm::ConnectionTrait;

    #[tokio::test]
    async fn migrated_sqlite_schema_is_ready() {
        let db = connect_in_memory().await;
        ensure_texture_search_ready(&db)
            .await
            .expect("a freshly migrated schema must pass the readiness check");
    }

    #[tokio::test]
    async fn every_missing_sqlite_object_fails_the_check_by_name() {
        for table in SQLITE_SEARCH_TABLES {
            for object in table.objects() {
                let db = connect_in_memory().await;
                let kind = if object == table.virtual_table {
                    "TABLE"
                } else {
                    "TRIGGER"
                };
                db.execute_unprepared(&format!("DROP {kind} {object}"))
                    .await
                    .unwrap();
                let error = ensure_texture_search_ready(&db)
                    .await
                    .expect_err("a dropped search object must fail the readiness check");
                assert!(
                    error.message().contains(object),
                    "{object} must be named: {}",
                    error.message()
                );
                assert!(
                    error
                        .message()
                        .contains("m20261201_000001_texture_search_indexes"),
                    "{}",
                    error.message()
                );
            }
        }
    }
}
