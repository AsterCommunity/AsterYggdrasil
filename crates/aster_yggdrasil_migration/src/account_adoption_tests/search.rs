//! After the adoption a database holds exactly the texture search objects the application's
//! readiness check requires (`crate::texture_search`), so every migrated database starts: a new
//! one and an upgraded one, on every backend. The catalog's search objects are compared with that
//! set, so the username search the reshape dropped is never left behind.

use std::collections::BTreeSet;

use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use super::database::{Database, migrate};
use super::upgrade::legacy_database;
use crate::texture_search::{
    MYSQL_FULLTEXT_INDEXES, POSTGRES_TRIGRAM_EXTENSION, POSTGRES_TRIGRAM_INDEXES,
    SQLITE_SEARCH_TABLES,
};

/// The names of `sql`'s first column.
async fn names(db: &DatabaseConnection, sql: &str) -> BTreeSet<String> {
    db.query_all_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .into_iter()
        .map(|row| row.try_get_by_index::<String>(0).unwrap())
        .collect()
}

/// Every search object of the backend's kind the catalog holds, and the set texture search
/// reads.
async fn search_objects(db: &DatabaseConnection) -> (BTreeSet<String>, BTreeSet<String>) {
    let owned = |names: Vec<&str>| names.into_iter().map(str::to_owned).collect();
    match db.get_database_backend() {
        DatabaseBackend::Sqlite => (
            // FTS virtual tables and their triggers; the shadow tables (`<table>_data`, ...)
            // do not end with `_search_fts`.
            names(
                db,
                r"SELECT name FROM sqlite_master WHERE (type = 'table' AND name LIKE '%\_search\_fts' ESCAPE '\') OR (type = 'trigger' AND name LIKE '%\_search\_fts\_%' ESCAPE '\')",
            )
            .await,
            owned(
                SQLITE_SEARCH_TABLES
                    .iter()
                    .flat_map(|table| table.objects())
                    .collect(),
            ),
        ),
        DatabaseBackend::Postgres => {
            let mut existing = names(
                db,
                "SELECT indexname FROM pg_indexes WHERE schemaname = current_schema() \
                 AND indexdef LIKE '%gin_trgm_ops%'",
            )
            .await;
            existing.extend(
                names(
                    db,
                    &format!(
                        "SELECT extname FROM pg_extension WHERE extname = '{POSTGRES_TRIGRAM_EXTENSION}'"
                    ),
                )
                .await,
            );
            let mut expected: BTreeSet<String> =
                owned(POSTGRES_TRIGRAM_INDEXES.iter().map(|index| index.name).collect());
            expected.insert(POSTGRES_TRIGRAM_EXTENSION.to_owned());
            (existing, expected)
        }
        DatabaseBackend::MySql => (
            names(
                db,
                "SELECT DISTINCT index_name FROM information_schema.statistics \
                 WHERE table_schema = DATABASE() AND index_type = 'FULLTEXT'",
            )
            .await,
            owned(MYSQL_FULLTEXT_INDEXES.iter().map(|index| index.name).collect()),
        ),
        other => panic!("no test backend {other:?}"),
    }
}

/// Asserts the catalog holds exactly the search objects texture search reads.
async fn assert_search_ready(db: &DatabaseConnection, database: &str) {
    let (existing, expected) = search_objects(db).await;
    assert_eq!(existing, expected, "{database}");
}

#[tokio::test]
async fn a_new_database_has_exactly_the_search_objects_texture_search_reads() {
    let database = Database::new("ygg_adoption_search_new").await;
    migrate(&database.db).await.unwrap();
    assert_search_ready(&database.db, "new").await;
    database.cleanup().await;
}

#[tokio::test]
async fn an_upgraded_database_has_exactly_the_search_objects_texture_search_reads() {
    let database = legacy_database("ygg_adoption_search_upgrade").await;
    migrate(&database.db).await.unwrap();
    assert_search_ready(&database.db, "upgraded").await;
    database.cleanup().await;
}
