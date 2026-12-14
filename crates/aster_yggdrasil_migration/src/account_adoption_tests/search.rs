//! After the adoption a database holds exactly the texture search objects the application's
//! readiness check requires (`CURRENT_*`), so every migrated database starts: a new one and an
//! upgraded one, on every backend. The username search the reshape dropped is never left behind.

use std::collections::BTreeSet;

use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use super::database::{Database, migrate};
use super::upgrade::legacy_database;
use crate::texture_search::{
    CURRENT_MYSQL_FULLTEXT_INDEXES, CURRENT_POSTGRES_TRIGRAM_INDEXES, CURRENT_SQLITE_SEARCH_TABLES,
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

/// The search objects the readiness check requires and the ones `m20261201` created that it no
/// longer does, with the backend's existing names, read from the catalog as the check reads it.
async fn search_objects(
    db: &DatabaseConnection,
) -> (Vec<&'static str>, Vec<&'static str>, BTreeSet<String>) {
    let split = |created: Vec<&'static str>, current: Vec<&'static str>| {
        let dropped = created
            .into_iter()
            .filter(|name| !current.contains(name))
            .collect();
        (current, dropped)
    };
    match db.get_database_backend() {
        DatabaseBackend::Sqlite => {
            let (current, dropped) = split(
                SQLITE_SEARCH_TABLES
                    .iter()
                    .flat_map(|table| table.objects())
                    .collect(),
                CURRENT_SQLITE_SEARCH_TABLES
                    .iter()
                    .flat_map(|table| table.objects())
                    .collect(),
            );
            let existing = names(db, "SELECT name FROM sqlite_master").await;
            (current, dropped, existing)
        }
        DatabaseBackend::Postgres => {
            let (mut current, dropped) = split(
                POSTGRES_TRIGRAM_INDEXES
                    .iter()
                    .map(|index| index.name)
                    .collect(),
                CURRENT_POSTGRES_TRIGRAM_INDEXES
                    .iter()
                    .map(|index| index.name)
                    .collect(),
            );
            current.push(POSTGRES_TRIGRAM_EXTENSION);
            let mut existing = names(
                db,
                "SELECT indexname FROM pg_indexes WHERE schemaname = current_schema()",
            )
            .await;
            existing.extend(names(db, "SELECT extname FROM pg_extension").await);
            (current, dropped, existing)
        }
        DatabaseBackend::MySql => {
            let (current, dropped) = split(
                MYSQL_FULLTEXT_INDEXES
                    .iter()
                    .map(|index| index.name)
                    .collect(),
                CURRENT_MYSQL_FULLTEXT_INDEXES
                    .iter()
                    .map(|index| index.name)
                    .collect(),
            );
            let existing = names(
                db,
                "SELECT DISTINCT index_name FROM information_schema.statistics \
                 WHERE table_schema = DATABASE() AND index_type = 'FULLTEXT'",
            )
            .await;
            (current, dropped, existing)
        }
        other => panic!("no test backend {other:?}"),
    }
}

/// Asserts every required object exists and none of the dropped ones does.
async fn assert_search_ready(db: &DatabaseConnection, database: &str) {
    let (current, dropped, existing) = search_objects(db).await;
    assert!(!dropped.is_empty(), "the reshape drops the username search");
    for name in current {
        assert!(existing.contains(name), "{database}: {name} is required");
    }
    for name in dropped {
        assert!(!existing.contains(name), "{database}: {name} was dropped");
    }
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
