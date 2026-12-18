//! The released statements, checked against a mock connection: the frozen object lists of this
//! migration, not the application's current ones.
#![expect(
    clippy::indexing_slicing,
    reason = "Tests index transaction logs and fresh rows with known column counts."
)]

use std::collections::BTreeMap;

use sea_orm::{DbBackend, DbErr, MockDatabase, MockExecResult, Value};
use sea_orm_migration::prelude::*;

use super::{MYSQL_FULLTEXT_INDEXES, Migration, POSTGRES_TRIGRAM_INDEXES};

fn statements(db: sea_orm::DatabaseConnection) -> Vec<String> {
    db.into_transaction_log()
        .into_iter()
        .flat_map(|transaction| {
            transaction
                .statements()
                .iter()
                .map(|statement| statement.sql.clone())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn has_index(present: bool) -> Vec<BTreeMap<&'static str, Value>> {
    vec![BTreeMap::from([("has_index", Value::from(present))])]
}

#[tokio::test]
async fn postgres_migration_installs_pg_trgm_and_drops_only_its_indexes() {
    let up = MockDatabase::new(DbBackend::Postgres)
        .append_exec_results((0..5).map(|_| MockExecResult::default()))
        .into_connection();
    Migration.up(&SchemaManager::new(&up)).await.unwrap();
    let sql = statements(up);
    assert!(
        sql[0].contains(r#"CREATE EXTENSION IF NOT EXISTS "pg_trgm""#),
        "{sql:?}"
    );
    for (statement, index) in sql[1..].iter().zip(POSTGRES_TRIGRAM_INDEXES) {
        assert!(statement.contains(index.name), "{statement}");
        assert!(statement.contains("gin_trgm_ops"), "{statement}");
        assert!(statement.contains("IF NOT EXISTS"), "{statement}");
    }

    let down = MockDatabase::new(DbBackend::Postgres)
        .append_exec_results((0..4).map(|_| MockExecResult::default()))
        .into_connection();
    Migration.down(&SchemaManager::new(&down)).await.unwrap();
    let sql = statements(down);
    assert_eq!(sql.len(), 4, "the extension stays installed: {sql:?}");
    assert!(
        sql.iter()
            .all(|statement| statement.starts_with("DROP INDEX IF EXISTS"))
    );
}

#[tokio::test]
async fn mysql_migration_creates_missing_indexes_with_stopwords_off() {
    // The first index already exists (a resumed run): it is skipped.
    let db = MockDatabase::new(DbBackend::MySql)
        .append_query_results([
            has_index(true),
            has_index(false),
            has_index(false),
            has_index(false),
        ])
        .append_exec_results((0..5).map(|_| MockExecResult::default()))
        .into_connection();
    Migration.up(&SchemaManager::new(&db)).await.unwrap();
    let execs = statements(db)
        .into_iter()
        .filter(|statement| !statement.starts_with("SELECT"))
        .collect::<Vec<_>>();
    assert_eq!(
        execs.first().map(String::as_str),
        Some("SET SESSION innodb_ft_enable_stopword = OFF")
    );
    assert_eq!(
        execs.last().map(String::as_str),
        Some("SET SESSION innodb_ft_enable_stopword = ON")
    );
    let created = &execs[1..execs.len() - 1];
    assert_eq!(created.len(), 3, "{execs:?}");
    for (statement, index) in created.iter().zip(&MYSQL_FULLTEXT_INDEXES[1..]) {
        assert!(statement.contains(index.name), "{statement}");
        assert!(statement.ends_with("WITH PARSER ngram"), "{statement}");
    }
}

#[tokio::test]
async fn mysql_migration_restores_stopwords_when_index_creation_fails() {
    let db = MockDatabase::new(DbBackend::MySql)
        .append_query_results([has_index(false)])
        .append_exec_results([MockExecResult::default()])
        .append_exec_errors([DbErr::Custom("disk full".into())])
        .append_exec_results([MockExecResult::default()])
        .into_connection();
    let error = Migration.up(&SchemaManager::new(&db)).await.unwrap_err();
    assert!(error.to_string().contains("disk full"), "{error}");
    let sql = statements(db);
    assert_eq!(
        sql.last().map(String::as_str),
        Some("SET SESSION innodb_ft_enable_stopword = ON")
    );
}

#[tokio::test]
async fn mysql_migration_down_drops_only_existing_indexes() {
    let db = MockDatabase::new(DbBackend::MySql)
        .append_query_results([
            has_index(true),
            has_index(false),
            has_index(true),
            has_index(false),
        ])
        .append_exec_results((0..2).map(|_| MockExecResult::default()))
        .into_connection();
    Migration.down(&SchemaManager::new(&db)).await.unwrap();
    let drops = statements(db)
        .into_iter()
        .filter(|statement| statement.starts_with("DROP INDEX"))
        .collect::<Vec<_>>();
    assert_eq!(drops.len(), 2, "{drops:?}");
    assert!(drops[0].contains(MYSQL_FULLTEXT_INDEXES[0].name));
    assert!(drops[1].contains(MYSQL_FULLTEXT_INDEXES[2].name));
}
