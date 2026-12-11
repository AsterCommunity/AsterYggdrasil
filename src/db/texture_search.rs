//! Startup readiness of the texture search indexes.
//!
//! The indexes are created by migration `m20261201_000001_texture_search_indexes`
//! (the account display name's by `m20261211_000004_reshape_users`, which also drops the
//! username search: Forge's account search matches usernames) and maintained by the database
//! (see `aster_yggdrasil_migration::texture_search`). The check requires exactly the objects
//! texture search reads (the `CURRENT_*` lists).
//! Search would still return correct rows without them on PostgreSQL and MySQL
//! (slowly), but SQLite queries the FTS tables directly and its triggers are the
//! only thing keeping them current, so a missing object is a broken schema:
//! startup refuses to continue instead of serving silently wrong or slow search.

use std::collections::BTreeSet;

use aster_yggdrasil_migration::texture_search::{
    CURRENT_MYSQL_FULLTEXT_INDEXES, CURRENT_POSTGRES_TRIGRAM_INDEXES, CURRENT_SQLITE_SEARCH_TABLES,
    POSTGRES_TRIGRAM_EXTENSION,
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
            let expected = CURRENT_SQLITE_SEARCH_TABLES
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
            let mut expected = CURRENT_POSTGRES_TRIGRAM_INDEXES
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
            let expected = CURRENT_MYSQL_FULLTEXT_INDEXES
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
        "texture search indexes are missing on {backend:?}: {}; they are created by migrations \
         m20261201_000001_texture_search_indexes and m20261211_000004_reshape_users and must \
         not be dropped",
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
    use std::collections::BTreeMap;

    use super::ensure_texture_search_ready;
    use crate::runtime::test_support::connect_in_memory;
    use aster_yggdrasil_migration::texture_search::{
        CURRENT_MYSQL_FULLTEXT_INDEXES, CURRENT_POSTGRES_TRIGRAM_INDEXES,
        CURRENT_SQLITE_SEARCH_TABLES, MYSQL_FULLTEXT_INDEXES, POSTGRES_TRIGRAM_INDEXES,
        SearchIndex,
    };
    use sea_orm::{ConnectionTrait, DbBackend, DbErr, MockDatabase, MockExecResult, Value};

    fn name_rows(column: &'static str, names: &[&str]) -> Vec<BTreeMap<&'static str, Value>> {
        names
            .iter()
            .map(|name| BTreeMap::from([(column, Value::from(*name))]))
            .collect()
    }

    fn index_names(indexes: &[SearchIndex]) -> Vec<&'static str> {
        indexes.iter().map(|index| index.name).collect()
    }

    #[tokio::test]
    async fn postgres_check_requires_every_trigram_index_and_the_extension() {
        let all = index_names(&CURRENT_POSTGRES_TRIGRAM_INDEXES);
        let ready = MockDatabase::new(DbBackend::Postgres)
            .append_query_results([
                name_rows("indexname", &all),
                name_rows("extname", &["pg_trgm"]),
            ])
            .into_connection();
        ensure_texture_search_ready(&ready).await.unwrap();
        let log = ready.into_transaction_log();
        let sql = format!("{log:?}");
        assert!(sql.contains("pg_indexes"), "{sql}");
        assert!(sql.contains("current_schema()"), "{sql}");
        assert!(sql.contains("pg_extension"), "{sql}");
        for name in &all {
            assert!(sql.contains(name), "{name} must be queried: {sql}");
        }

        let broken = MockDatabase::new(DbBackend::Postgres)
            .append_query_results([name_rows("indexname", &all[1..]), Vec::new()])
            .into_connection();
        let error = ensure_texture_search_ready(&broken).await.unwrap_err();
        assert!(error.message().contains(all[0]), "{}", error.message());
        assert!(error.message().contains("pg_trgm"), "{}", error.message());
        for present in &all[1..] {
            assert!(!error.message().contains(present), "{}", error.message());
        }
    }

    #[tokio::test]
    async fn mysql_check_requires_every_fulltext_index() {
        let all = index_names(&CURRENT_MYSQL_FULLTEXT_INDEXES);
        let ready = MockDatabase::new(DbBackend::MySql)
            .append_query_results([name_rows("index_name", &all)])
            .into_connection();
        ensure_texture_search_ready(&ready).await.unwrap();
        let sql = format!("{:?}", ready.into_transaction_log());
        assert!(sql.contains("index_type = 'FULLTEXT'"), "{sql}");
        assert!(sql.contains("table_schema = DATABASE()"), "{sql}");

        let broken = MockDatabase::new(DbBackend::MySql)
            .append_query_results([name_rows("index_name", &all[..2])])
            .into_connection();
        let error = ensure_texture_search_ready(&broken).await.unwrap_err();
        for missing in &all[2..] {
            assert!(error.message().contains(missing), "{}", error.message());
        }
        assert!(error.message().contains("MySql"), "{}", error.message());
    }

    #[tokio::test]
    async fn sqlite_without_trigram_support_fails_with_the_version() {
        let db = MockDatabase::new(DbBackend::Sqlite)
            .append_exec_results([MockExecResult::default()])
            .append_exec_errors([DbErr::Custom("no such tokenizer: trigram".into())])
            .append_exec_results([MockExecResult::default()])
            .append_query_results([vec![BTreeMap::from([(
                "sqlite_version()",
                Value::from("3.31.0"),
            )])]])
            .into_connection();
        let error = ensure_texture_search_ready(&db).await.unwrap_err();
        assert!(
            error.message().contains("trigram tokenizer"),
            "{}",
            error.message()
        );
        assert!(
            error.message().contains("sqlite_version=3.31.0"),
            "{}",
            error.message()
        );
        assert!(
            error.message().contains("no such tokenizer"),
            "{}",
            error.message()
        );
    }

    #[tokio::test]
    async fn database_failures_during_the_check_are_errors_not_a_pass() {
        let empty_version = MockDatabase::new(DbBackend::Sqlite)
            .append_exec_results([MockExecResult::default()])
            .append_exec_errors([DbErr::Custom("fts5 unavailable".into())])
            .append_exec_results([MockExecResult::default()])
            .append_query_results([Vec::<BTreeMap<&str, Value>>::new()])
            .into_connection();
        let error = ensure_texture_search_ready(&empty_version)
            .await
            .unwrap_err();
        assert!(error.message().contains("no row"), "{}", error.message());

        let failing = MockDatabase::new(DbBackend::Postgres)
            .append_query_errors([DbErr::Custom("connection reset".into())])
            .into_connection();
        assert!(ensure_texture_search_ready(&failing).await.is_err());
    }

    fn search_migration() -> Box<dyn aster_yggdrasil_migration::MigrationTrait> {
        use aster_yggdrasil_migration::MigratorTrait;
        aster_yggdrasil_migration::Migrator::migrations()
            .into_iter()
            .find(|migration| migration.name() == "m20261201_000001_texture_search_indexes")
            .expect("the search migration is registered")
    }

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
        search_migration()
            .up(&aster_yggdrasil_migration::SchemaManager::new(&up))
            .await
            .unwrap();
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
        search_migration()
            .down(&aster_yggdrasil_migration::SchemaManager::new(&down))
            .await
            .unwrap();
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
        search_migration()
            .up(&aster_yggdrasil_migration::SchemaManager::new(&db))
            .await
            .unwrap();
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
        let error = search_migration()
            .up(&aster_yggdrasil_migration::SchemaManager::new(&db))
            .await
            .unwrap_err();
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
        search_migration()
            .down(&aster_yggdrasil_migration::SchemaManager::new(&db))
            .await
            .unwrap();
        let drops = statements(db)
            .into_iter()
            .filter(|statement| statement.starts_with("DROP INDEX"))
            .collect::<Vec<_>>();
        assert_eq!(drops.len(), 2, "{drops:?}");
        assert!(drops[0].contains(MYSQL_FULLTEXT_INDEXES[0].name));
        assert!(drops[1].contains(MYSQL_FULLTEXT_INDEXES[2].name));
    }

    #[tokio::test]
    async fn migrated_sqlite_schema_is_ready() {
        let db = connect_in_memory().await.db;
        ensure_texture_search_ready(&db)
            .await
            .expect("a freshly migrated schema must pass the readiness check");
    }

    /// The username search the account adoption dropped is not texture search any more: a
    /// migrated schema has none of its objects and passes, and the check never asks for them.
    #[tokio::test]
    async fn the_dropped_username_search_is_not_required() {
        let db = connect_in_memory().await.db;
        let leftovers = db
            .query_all_raw(sea_orm::Statement::from_string(
                DbBackend::Sqlite,
                "SELECT name FROM sqlite_master WHERE name LIKE 'users_search_fts%' \
                 OR name LIKE 'trg_users_search_fts%'",
            ))
            .await
            .unwrap();
        assert!(
            leftovers.is_empty(),
            "the reshape drops the username search"
        );
        ensure_texture_search_ready(&db).await.unwrap();

        let dropped = |name: &str| {
            !CURRENT_POSTGRES_TRIGRAM_INDEXES
                .iter()
                .chain(&CURRENT_MYSQL_FULLTEXT_INDEXES)
                .any(|index| index.name == name)
        };
        for index in POSTGRES_TRIGRAM_INDEXES
            .iter()
            .chain(&MYSQL_FULLTEXT_INDEXES)
        {
            if index.table == "users" || index.table == "user_profiles" {
                assert!(dropped(index.name), "{} is not required", index.name);
            }
        }
    }

    #[tokio::test]
    async fn every_missing_sqlite_object_fails_the_check_by_name() {
        for table in CURRENT_SQLITE_SEARCH_TABLES {
            for object in table.objects() {
                let db = connect_in_memory().await.db;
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
