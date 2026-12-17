//! Player names unique ignoring letter case (#174): `m20261212_000003_player_name_keys` fills the
//! keys and holds them in a unique index, refusing case-only duplicates first and resuming a run
//! a crash cut short; the upgrade preflight reports them together with colliding usernames, before
//! any migration changes anything.

use aster_forge_db_migration::testing::{ProductMigrationStop, capture_schema};
use aster_forge_validation::name_key::FoldedName;
use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::{
    Alias, Expr, MigrationName, MigrationTrait, MigratorTrait, Query,
};
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, FromQueryResult, JsonValue, Statement,
};

use super::FIRST;
use super::database::{Database, migrate, migrations_error, recorded, scalar};
use super::legacy::{self, NewUser};
use crate::Migrator;
use crate::m20261212_000003_player_name_keys::Migration as PlayerNameKeys;
use crate::test_support::migrate_until;
use crate::upgrade_preflight::upgrade_preflight;

const MIGRATION: &str = "m20261212_000003_player_name_keys";
const NAME_KEY_UNIQUE: &str = "idx_minecraft_profiles_name_key_unique";

fn key(name: &str) -> Vec<u8> {
    FoldedName::new(name).key().as_bytes().to_vec()
}

/// A legacy database (before the adoption) with one account, owner of every profile.
async fn legacy_database(prefix: &str) -> Database {
    let database = Database::new(prefix).await;
    migrate_until(&database.db, ProductMigrationStop::Before(FIRST)).await;
    legacy::user(&database.db, &NewUser::new(1, "owner")).await;
    database
}

/// MySQL's legacy `name` and `username` columns compare without case, so their unique indexes
/// never held two values that differ only in case; a database created with a binary collation
/// could. The conflict cases make the columns binary first so MySQL can hold the conflict too.
pub(super) async fn hold_case_only_duplicates(db: &DatabaseConnection) {
    if db.get_database_backend() != DatabaseBackend::MySql {
        return;
    }
    for (table, column, length) in [
        ("minecraft_profiles", "name", 16),
        ("users", "username", 64),
    ] {
        let sql = format!(
            "ALTER TABLE {table} MODIFY {column} VARCHAR({length}) \
             CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL"
        );
        db.execute_raw(Statement::from_string(DatabaseBackend::MySql, sql))
            .await
            .unwrap_or_else(|error| panic!("{table}.{column} takes a binary collation: {error}"));
    }
}

/// A profile row as the previous release stored it, without a key, owned by account 1.
async fn profile(db: &DatabaseConnection, id: i64, name: &str) {
    let mut insert = Query::insert();
    insert
        .into_table(Alias::new("minecraft_profiles"))
        .columns(
            [
                "id",
                "user_id",
                "uuid",
                "name",
                "texture_model",
                "uploadable_textures",
                "created_at",
                "updated_at",
            ]
            .map(Alias::new),
        )
        .values_panic([
            Expr::val(id),
            Expr::val(1_i64),
            Expr::val(format!("{id:032x}")),
            Expr::val(name),
            Expr::val("default"),
            Expr::val("skin,cape"),
            Expr::cust("CURRENT_TIMESTAMP"),
            Expr::cust("CURRENT_TIMESTAMP"),
        ]);
    db.execute(&insert)
        .await
        .unwrap_or_else(|error| panic!("profile {name}: {error}"));
}

async fn names_and_keys(db: &DatabaseConnection) -> Vec<(String, Vec<u8>)> {
    db.query_all_raw(Statement::from_string(
        db.get_database_backend(),
        "SELECT name, name_key FROM minecraft_profiles ORDER BY id",
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get_by_index::<String>(0).unwrap(),
            row.try_get_by_index::<Vec<u8>>(1).unwrap(),
        )
    })
    .collect()
}

async fn has_name_key(db: &DatabaseConnection) -> bool {
    SchemaManager::new(db)
        .has_column("minecraft_profiles", "name_key")
        .await
        .unwrap()
}

/// Runs `sql` with `key` bound, in the backend's placeholder style.
async fn execute_with_key(
    db: &DatabaseConnection,
    sql: &str,
    key: Option<Vec<u8>>,
) -> Result<(), sea_orm_migration::sea_orm::DbErr> {
    let backend = db.get_database_backend();
    let sql = if backend == DatabaseBackend::Postgres {
        sql.replace('?', "$1")
    } else {
        sql.to_owned()
    };
    db.execute_raw(Statement::from_sql_and_values(backend, sql, [key.into()]))
        .await
        .map(drop)
}

async fn execute(db: &DatabaseConnection, sql: &str) {
    db.execute_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

/// The upgrade fills a key for every profile; the unique index then refuses a name that differs
/// only in case, and a row without a key is refused on insert and on update (on SQLite by the
/// triggers).
#[tokio::test]
async fn the_upgrade_fills_every_key_and_the_index_refuses_case_only_duplicates() {
    let database = legacy_database("ygg_player_names_fill").await;
    let db = &database.db;
    for (id, name) in [(1, "Steve"), (2, "alex_2"), (3, "Notch")] {
        profile(db, id, name).await;
    }

    migrate(db).await.unwrap();

    assert_eq!(
        names_and_keys(db).await,
        [
            ("Steve".to_owned(), key("Steve")),
            ("alex_2".to_owned(), key("alex_2")),
            ("Notch".to_owned(), key("Notch")),
        ]
    );
    assert_eq!(key("Steve"), key("steve"), "the key ignores case");
    assert!(
        SchemaManager::new(db)
            .has_index("minecraft_profiles", NAME_KEY_UNIQUE)
            .await
            .unwrap()
    );
    let insert = "INSERT INTO minecraft_profiles (id, user_id, uuid, name, name_key, \
                  texture_model, uploadable_textures, created_at, updated_at) \
                  VALUES (9, 1, '00000000000000000000000000000009', 'STEVE', ?, 'default', \
                  'skin,cape', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)";
    let duplicate = execute_with_key(db, insert, Some(key("STEVE")))
        .await
        .expect_err("a case-only duplicate must be refused");
    assert_eq!(
        aster_forge_db::database_error_kind(&duplicate),
        Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint),
        "{duplicate}"
    );
    let keyless = execute_with_key(db, &insert.replace("'STEVE'", "'Jeb_'"), None)
        .await
        .expect_err("a row without a key must be refused");
    assert!(keyless.to_string().contains("name_key"), "{keyless}");
    let cleared = execute_with_key(
        db,
        "UPDATE minecraft_profiles SET name_key = ? WHERE id = 1",
        None,
    )
    .await
    .expect_err("clearing a key must be refused");
    assert!(cleared.to_string().contains("name_key"), "{cleared}");
    database.cleanup().await;
}

/// The migration's own check (the second line): names that differ only in case refuse it before
/// any DDL of its own, listing them, and renaming nothing; once renamed, the upgrade goes through.
#[tokio::test]
async fn case_only_player_names_refuse_the_migration_before_its_ddl() {
    let database = legacy_database("ygg_player_names_refused").await;
    let db = &database.db;
    hold_case_only_duplicates(db).await;
    for (id, name) in [(1, "Steve"), (2, "steve"), (3, "Notch")] {
        profile(db, id, name).await;
    }

    let detail = migrations_error(migrate(db).await.unwrap_err())
        .operator_detail()
        .to_string();

    for expected in [
        r#"minecraft_profiles scope []: id 1 ("Steve"), id 2 ("steve")"#,
        "UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;",
    ] {
        assert!(
            detail.contains(expected),
            "{expected} missing from {detail}"
        );
    }
    assert!(!detail.contains("Notch"), "{detail}");
    assert!(!recorded(db, MIGRATION).await);
    assert!(
        !has_name_key(db).await,
        "the refused migration added nothing"
    );
    assert_eq!(
        scalar(
            db,
            "SELECT COUNT(*) FROM minecraft_profiles WHERE name = 'steve'"
        )
        .await,
        1,
        "nothing renamed"
    );

    execute(
        db,
        "UPDATE minecraft_profiles SET name = 'steve_2' WHERE id = 2",
    )
    .await;
    migrate(db).await.expect("the renamed rows upgrade");
    assert_eq!(
        names_and_keys(db).await,
        [
            ("Steve".to_owned(), key("Steve")),
            ("steve_2".to_owned(), key("steve_2")),
            ("Notch".to_owned(), key("Notch")),
        ]
    );
    database.cleanup().await;
}

/// On MySQL each DDL statement commits on its own, so a crash can leave the key column behind
/// with its keys missing or wrong, or even the unique index without the run's record. The next
/// run resumes: it keeps the column, writes every key that differs, and finishes.
#[tokio::test]
async fn the_migration_resumes_a_run_a_crash_cut_short() {
    for (prefix, with_index) in [
        ("ygg_player_names_resume", false),
        ("ygg_player_names_unrecorded", true),
    ] {
        let database = legacy_database(prefix).await;
        let db = &database.db;
        for (id, name) in [(1, "Steve"), (2, "alex_2")] {
            profile(db, id, name).await;
        }
        migrate_until(db, ProductMigrationStop::Before(MIGRATION)).await;
        let column_type = match db.get_database_backend() {
            DatabaseBackend::MySql => "BINARY(16)",
            DatabaseBackend::Postgres => "BYTEA",
            _ => "BLOB",
        };
        execute(
            db,
            &format!("ALTER TABLE minecraft_profiles ADD COLUMN name_key {column_type} NULL"),
        )
        .await;
        execute_with_key(
            db,
            "UPDATE minecraft_profiles SET name_key = ? WHERE id = 1",
            Some(key("Herobrine")),
        )
        .await
        .expect("a wrong key stores");
        if with_index {
            execute_with_key(
                db,
                "UPDATE minecraft_profiles SET name_key = ? WHERE id = 2",
                Some(key("alex_2")),
            )
            .await
            .expect("a key stores");
            execute(
                db,
                &format!("CREATE UNIQUE INDEX {NAME_KEY_UNIQUE} ON minecraft_profiles (name_key)"),
            )
            .await;
        }

        migrate_until(db, ProductMigrationStop::Through(MIGRATION)).await;

        assert_eq!(
            names_and_keys(db).await,
            [
                ("Steve".to_owned(), key("Steve")),
                ("alex_2".to_owned(), key("alex_2")),
            ],
            "{prefix}"
        );
        assert!(recorded(db, MIGRATION).await, "{prefix}");
        if db.get_database_backend() != DatabaseBackend::Sqlite {
            let keyless = execute_with_key(
                db,
                "UPDATE minecraft_profiles SET name_key = ? WHERE id = 1",
                None,
            )
            .await;
            assert!(
                keyless.is_err(),
                "{prefix}: the resumed run makes the key required"
            );
        }
        database.cleanup().await;
    }
}

#[tokio::test]
async fn the_migration_cannot_be_rolled_back() {
    let database = Database::new("ygg_player_names_down").await;
    let error = PlayerNameKeys
        .down(&SchemaManager::new(&database.db))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("irreversible"), "{error}");
    database.cleanup().await;
}

/// Every table of the database: its schema (Forge's capture) and its rows, for "nothing changed".
pub(super) async fn whole_database(
    db: &DatabaseConnection,
) -> Vec<(String, Vec<String>, Vec<String>)> {
    let backend = db.get_database_backend();
    let tables = match backend {
        DatabaseBackend::Sqlite => {
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
             ORDER BY name"
        }
        DatabaseBackend::MySql => {
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() \
             ORDER BY TABLE_NAME"
        }
        _ => {
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = current_schema() ORDER BY table_name"
        }
    };
    let names: Vec<String> = db
        .query_all_raw(Statement::from_string(backend, tables))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect();
    let quote = if backend == DatabaseBackend::MySql {
        '`'
    } else {
        '"'
    };
    let mut snapshot = Vec::new();
    for table in names {
        let schema = capture_schema(db, &table).await.lines().to_vec();
        let mut rows: Vec<String> = db
            .query_all_raw(Statement::from_string(
                backend,
                format!("SELECT * FROM {quote}{table}{quote}"),
            ))
            .await
            .unwrap()
            .iter()
            .map(|row| JsonValue::from_query_result(row, "").unwrap().to_string())
            .collect();
        rows.sort();
        snapshot.push((table, schema, rows));
    }
    snapshot
}

/// Usernames and player names that differ only in case, in one legacy database.
async fn conflicting_database(prefix: &str) -> Database {
    let database = Database::new(prefix).await;
    let db = &database.db;
    migrate_until(db, ProductMigrationStop::Before(FIRST)).await;
    hold_case_only_duplicates(db).await;
    for user in [NewUser::new(1, "Alice"), NewUser::new(2, "alice")] {
        legacy::user(db, &user).await;
    }
    for (id, name) in [(1, "Steve"), (2, "steve"), (3, "Notch")] {
        profile(db, id, name).await;
    }
    database
}

/// Both kinds of conflict in one report.
fn assert_both_listed(report: &str) {
    for expected in [
        r#""alice": account 1 "Alice", account 2 "alice""#,
        r#"minecraft_profiles scope []: id 1 ("Steve"), id 2 ("steve")"#,
        "UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;",
    ] {
        assert!(
            report.contains(expected),
            "{expected} missing from {report}"
        );
    }
    assert!(!report.contains("Notch"), "{report}");
}

fn every_migration() -> Vec<String> {
    Migrator::migrations()
        .iter()
        .map(|migration| migration.name().to_owned())
        .collect()
}

/// The preflight itself: both kinds reported in one error, the database read only.
#[tokio::test]
async fn the_preflight_reports_both_kinds_and_changes_nothing() {
    let database = conflicting_database("ygg_upgrade_preflight").await;
    let db = &database.db;
    let before = whole_database(db).await;

    let error = upgrade_preflight(&SchemaManager::new(db), &every_migration())
        .await
        .unwrap_err();

    assert_both_listed(&error.to_string());
    assert_eq!(whole_database(db).await, before, "the preflight only reads");
    database.cleanup().await;
}

/// A check runs only while the migration it guards is pending.
#[tokio::test]
async fn the_preflight_checks_only_pending_migrations() {
    let database = conflicting_database("ygg_upgrade_preflight_pending").await;
    let db = &database.db;
    let manager = SchemaManager::new(db);

    upgrade_preflight(&manager, &[])
        .await
        .expect("nothing pending, nothing checked");
    let only_names = upgrade_preflight(&manager, &[MIGRATION.to_owned()])
        .await
        .unwrap_err()
        .to_string();
    assert!(
        only_names.contains(r#"id 2 ("steve")"#) && !only_names.contains("alice"),
        "{only_names}"
    );
    database.cleanup().await;
}

/// The upgrade refuses both kinds together before any migration runs: on MySQL too, the schema
/// and the data stay byte for byte as before, no Forge table and no history row added.
#[tokio::test]
#[ignore = "AsterForge#874: needs the product preflight hook in Migrator::run"]
async fn the_upgrade_refuses_both_kinds_before_anything_changes() {
    let database = conflicting_database("ygg_upgrade_refused_unchanged").await;
    let db = &database.db;
    let before = whole_database(db).await;

    let detail = migrations_error(migrate(db).await.unwrap_err())
        .operator_detail()
        .to_string();

    assert_both_listed(&detail);
    assert!(!recorded(db, FIRST).await);
    assert_eq!(whole_database(db).await, before, "nothing changed");
    database.cleanup().await;
}
