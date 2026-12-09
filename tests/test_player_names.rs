//! Player names are unique ignoring letter case on every database (#174): Forge's name key holds
//! the unique index, lookups ignore ASCII letter case, and the upgrade refuses, renaming nothing,
//! while two stored names differ only in case.

#[macro_use]
mod common;

use aster_forge_db_migration::test_support::{ProductMigrationStop, run_product_migrations_until};
use aster_forge_validation::name_key::FoldedName;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::{minecraft_profile_repo, user_repo};
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::yggdrasil;
use aster_yggdrasil_migration::{Migrator, SchemaManager};
use aster_yggdrasil_model::types::user::UserRole;
use common::clock::{system_clock, wall_now};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};

const MIGRATION: &str = "m20261209_000003_player_name_keys";
/// The preflight that checks the player names with the logins, before any DDL of the upgrade.
const PREFLIGHT: &str = "m20261128_000001_require_canonical_logins";
const NAME_KEY_UNIQUE: &str = "idx_minecraft_profiles_name_key_unique";

async fn user(state: &AppState, username: &str) -> i64 {
    user_repo::create(
        state.writer_db(),
        wall_now(),
        username,
        &format!("{username}@example.com"),
        "hash",
        UserRole::User,
    )
    .await
    .unwrap()
    .id
}

/// A second profile whose name differs only in letter case is refused, for another account and
/// for the same one.
#[actix_web::test]
async fn a_name_that_differs_only_in_case_is_taken() {
    let state = common::setup().await;
    let steve = user(&state, "steve-owner").await;
    let alex = user(&state, "alex-owner").await;
    yggdrasil::create_profile(&state, steve, "Steve")
        .await
        .unwrap();

    for (owner, name) in [(alex, "steve"), (alex, "STEVE"), (steve, "sTeVe")] {
        let error = yggdrasil::create_profile(&state, owner, name)
            .await
            .unwrap_err();
        assert_eq!(
            error.api_error_code(),
            AsterErrorCode::MinecraftProfileNameTaken,
            "{name}"
        );
    }

    let other = yggdrasil::create_profile(&state, alex, "Alex")
        .await
        .unwrap();
    let error = yggdrasil::rename_profile(&state, other, "STEVE")
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::MinecraftProfileNameTaken
    );
}

/// A player may change only the letter case of their own name; the new spelling is kept.
#[actix_web::test]
async fn changing_only_the_case_of_ones_own_name_is_allowed() {
    let state = common::setup().await;
    let owner = user(&state, "case-owner").await;
    let profile = yggdrasil::create_profile(&state, owner, "Notch")
        .await
        .unwrap();

    let renamed = yggdrasil::rename_profile(&state, profile, "NOTCH")
        .await
        .unwrap();

    assert_eq!(renamed.profile.name, "NOTCH");
    assert_eq!(renamed.old_name, "Notch");
    let found = minecraft_profile_repo::find_by_name(state.writer_db(), "notch")
        .await
        .unwrap()
        .expect("the renamed profile is found in any case");
    assert_eq!(found.name, "NOTCH");
}

/// Lookups by name ignore ASCII letter case and return the stored spelling. A spelling outside
/// ASCII that Unicode folds to the same name (`ſ`, long s) finds nothing: player names compare
/// as in Minecraft.
#[actix_web::test]
async fn lookups_ignore_ascii_case_only() {
    let state = common::setup().await;
    let owner = user(&state, "lookup-owner").await;
    let steve = yggdrasil::create_profile(&state, owner, "Steve")
        .await
        .unwrap();
    let alex = yggdrasil::create_profile(&state, owner, "alex_2")
        .await
        .unwrap();

    for name in ["Steve", "steve", "STEVE"] {
        let found = minecraft_profile_repo::find_by_name(state.writer_db(), name)
            .await
            .unwrap()
            .expect("found ignoring case");
        assert_eq!(
            (found.id, found.name.as_str()),
            (steve.id, "Steve"),
            "{name}"
        );
    }
    assert!(
        minecraft_profile_repo::find_by_name(state.writer_db(), "\u{17F}teve")
            .await
            .unwrap()
            .is_none()
    );

    let names = ["STEVE", "Alex_2", "\u{17F}teve", "nobody"].map(str::to_owned);
    let ids: Vec<i64> = minecraft_profile_repo::list_by_names(state.writer_db(), &names)
        .await
        .unwrap()
        .iter()
        .map(|profile| profile.id)
        .collect();
    assert_eq!(ids, [steve.id, alex.id]);

    let summaries = yggdrasil::profiles_by_names(&state, &["sTEVE".to_owned()])
        .await
        .unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].name, "Steve");
}

/// The admin name filter ignores ASCII letter case like the other lookups, and a spelling that
/// is no player's name (`ſ`, long s) lists nothing.
#[actix_web::test]
async fn the_admin_name_filter_ignores_ascii_case_only() {
    let state = common::setup().await;
    let owner = user(&state, "filter-owner").await;
    let steve = yggdrasil::create_profile(&state, owner, "Steve")
        .await
        .unwrap();
    yggdrasil::create_profile(&state, owner, "Alex")
        .await
        .unwrap();

    let listed = async |name: &str| -> Vec<i64> {
        minecraft_profile_repo::list_cursor(
            state.writer_db(),
            minecraft_profile_repo::MinecraftProfileFilters {
                name: Some(name.to_owned()),
                ..Default::default()
            },
            10,
            None,
        )
        .await
        .unwrap()
        .items
        .iter()
        .map(|profile| profile.id)
        .collect()
    };
    assert_eq!(listed("STEVE").await, [steve.id]);
    assert_eq!(listed("\u{17F}teve").await, Vec::<i64>::new());
}

async fn connect(database_url: &str, backend: DbBackend) -> DatabaseConnection {
    match backend {
        DbBackend::Sqlite => aster_yggdrasil::db::open_database(
            &aster_forge_db::DatabaseConfig {
                url: database_url.to_owned().into(),
                pool_size: 1,
                retry_count: 0,
            },
            &aster_forge_metrics::NoopMetrics::arc(),
        )
        .await
        .expect("database should connect")
        .writer()
        .clone(),
        _ => sea_orm::Database::connect(database_url)
            .await
            .expect("database should connect"),
    }
}

async fn migrate_until(db: &DatabaseConnection, stop: ProductMigrationStop) {
    run_product_migrations_until::<Migrator>(
        db,
        aster_yggdrasil_migration::forge_migrations(),
        &aster_yggdrasil_migration::database_migration_lock_options(),
        stop,
        system_clock(),
    )
    .await
    .expect("the migrations up to the stop should apply");
}

/// Runs `sql` with `values` bound, in the backend's placeholder style (`?` becomes `$n` on
/// PostgreSQL).
async fn execute(
    db: &DatabaseConnection,
    backend: DbBackend,
    sql: &str,
    values: Vec<sea_orm::Value>,
) -> Result<sea_orm::ExecResult, sea_orm::DbErr> {
    let sql = if backend == DbBackend::Postgres {
        let mut numbered = String::new();
        for (index, part) in sql.split('?').enumerate() {
            if index > 0 {
                numbered.push_str(&format!("${index}"));
            }
            numbered.push_str(part);
        }
        numbered
    } else {
        sql.to_owned()
    };
    db.execute_raw(Statement::from_sql_and_values(backend, sql, values))
        .await
}

async fn insert_user(db: &DatabaseConnection, backend: DbBackend, id: i64, username: &str) {
    let now = wall_now();
    execute(
        db,
        backend,
        "INSERT INTO users (id, public_uuid, username, email, password_hash, role, status, \
         session_version, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'hash', 'user', 'active', 1, ?, ?)",
        vec![
            id.into(),
            uuid::Uuid::new_v4().simple().to_string().into(),
            username.into(),
            format!("{username}-{id}@example.com").into(),
            now.into(),
            now.into(),
        ],
    )
    .await
    .expect("user row should insert");
}

/// A profile row as a release before the name key stored it.
async fn insert_profile(db: &DatabaseConnection, backend: DbBackend, id: i64, name: &str) {
    let now = wall_now();
    execute(
        db,
        backend,
        "INSERT INTO minecraft_profiles (id, user_id, uuid, name, texture_model, \
         uploadable_textures, created_at, updated_at) \
         VALUES (?, 1, ?, ?, 'default', 'skin,cape', ?, ?)",
        vec![
            id.into(),
            uuid::Uuid::new_v4().simple().to_string().into(),
            name.into(),
            now.into(),
            now.into(),
        ],
    )
    .await
    .expect("profile row should insert");
}

async fn names_and_keys(db: &DatabaseConnection, backend: DbBackend) -> Vec<(String, Vec<u8>)> {
    db.query_all_raw(Statement::from_string(
        backend,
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

/// The single text value `sql` selects.
async fn text(db: &DatabaseConnection, backend: DbBackend, sql: &str) -> String {
    db.query_one_raw(Statement::from_string(backend, sql))
        .await
        .unwrap()
        .expect("one row")
        .try_get_by_index::<String>(0)
        .unwrap()
}

/// Whether `minecraft_profiles.name_key` is `NOT NULL` in the catalog (PostgreSQL, MySQL).
async fn name_key_not_null(db: &DatabaseConnection, backend: DbBackend) -> bool {
    let sql = match backend {
        DbBackend::MySql => {
            "SELECT IS_NULLABLE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() \
             AND TABLE_NAME = 'minecraft_profiles' AND COLUMN_NAME = 'name_key'"
        }
        _ => {
            "SELECT is_nullable FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name = 'minecraft_profiles' \
             AND column_name = 'name_key'"
        }
    };
    text(db, backend, sql).await == "NO"
}

fn key(name: &str) -> Vec<u8> {
    FoldedName::new(name).key().as_bytes().to_vec()
}

/// The migration fills a key for every existing row, the unique index refuses a name that
/// differs only in case, a row without a key is refused on insert and on update (on SQLite by
/// the triggers), and `down` takes it all back out.
async fn exercise_fill(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    insert_user(&db, backend, 1, "owner").await;
    for (id, name) in [(1, "Steve"), (2, "alex_2"), (3, "Notch")] {
        insert_profile(&db, backend, id, name).await;
    }

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;

    assert_eq!(
        names_and_keys(&db, backend).await,
        [
            ("Steve".to_owned(), key("Steve")),
            ("alex_2".to_owned(), key("alex_2")),
            ("Notch".to_owned(), key("Notch")),
        ]
    );
    assert_eq!(key("Steve"), key("steve"), "the key ignores case");
    let manager = SchemaManager::new(&db);
    assert!(
        manager
            .has_index("minecraft_profiles", NAME_KEY_UNIQUE)
            .await
            .unwrap()
    );

    let insert = async |id: i64, name: &str, name_key: Option<Vec<u8>>| {
        let now = wall_now();
        execute(
            &db,
            backend,
            "INSERT INTO minecraft_profiles (id, user_id, uuid, name, name_key, texture_model, \
             uploadable_textures, created_at, updated_at) \
             VALUES (?, 1, ?, ?, ?, 'default', 'skin,cape', ?, ?)",
            vec![
                id.into(),
                uuid::Uuid::new_v4().simple().to_string().into(),
                name.into(),
                name_key.into(),
                now.into(),
                now.into(),
            ],
        )
        .await
    };
    insert(9, "Herobrine", Some(key("Herobrine")))
        .await
        .expect("the same insert with a new name and its key goes through");

    let duplicate = insert(10, "STEVE", Some(key("STEVE")))
        .await
        .expect_err("a case-only duplicate must be refused");
    assert_eq!(
        aster_forge_db::database_error_kind(&duplicate),
        Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint),
        "{duplicate}"
    );
    let keyless = insert(11, "Jeb_", None)
        .await
        .expect_err("a row without a key must be refused");
    assert!(keyless.to_string().contains("name_key"), "{keyless}");
    if backend == DbBackend::MySql {
        // Outside strict mode MySQL stores the column's zero value (16 zero bytes) with a warning
        // instead of refusing an UPDATE to NULL; the product never writes NULL, and this test
        // only proves the column refuses it under the strict mode the server runs with.
        let mode = text(&db, backend, "SELECT @@SESSION.sql_mode").await;
        assert!(mode.contains("STRICT_TRANS_TABLES"), "{mode}");
    }
    let cleared = execute(
        &db,
        backend,
        "UPDATE minecraft_profiles SET name_key = NULL WHERE id = 1",
        Vec::new(),
    )
    .await
    .expect_err("clearing a key must be refused");
    assert!(cleared.to_string().contains("name_key"), "{cleared}");

    common::migrator::roll_back(&db, 1)
        .await
        .expect("the name key migration should roll back");
    assert!(
        !manager
            .has_column("minecraft_profiles", "name_key")
            .await
            .unwrap()
    );
    db.close().await.unwrap();
}

/// Migrates through the last migration of the previous release, so the preflight still runs.
async fn migrate_to_previous_release(db: &DatabaseConnection) {
    migrate_until(db, ProductMigrationStop::Before(PREFLIGHT)).await;
}

/// Two stored names that differ only in case (possible on SQLite and PostgreSQL, whose old
/// unique index compared case-sensitively) refuse the upgrade before any DDL. The refusal lists
/// them together with a username conflict found in the same run, and renames nothing. Once
/// renamed, the upgrade goes through.
async fn exercise_preflight_refusal(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_to_previous_release(&db).await;
    insert_user(&db, backend, 1, "Alice").await;
    insert_user(&db, backend, 2, "alice").await;
    for (id, name) in [(1, "Steve"), (2, "steve"), (3, "Notch")] {
        insert_profile(&db, backend, id, name).await;
    }

    let Err(error) = Migrator::run(&db, system_clock()).await else {
        panic!("names that differ only in case must refuse the upgrade");
    };
    let message = error.operator_detail().to_string();
    for expected in [
        "users.username \"alice\" is the canonical value of key 1 (\"Alice\"), key 2 (\"alice\")",
        "- minecraft_profiles scope",
        ": id 1 (\"Steve\"), id 2 (\"steve\")\n",
        "UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;",
    ] {
        assert!(
            message.contains(expected),
            "{expected} missing from {message}"
        );
    }
    assert!(!message.contains("Notch"), "{message}");
    let manager = SchemaManager::new(&db);
    assert!(
        !manager
            .has_column("minecraft_profiles", "name_key")
            .await
            .unwrap(),
        "nothing changed"
    );

    for sql in [
        "UPDATE users SET username = 'alice2' WHERE id = 2",
        "UPDATE minecraft_profiles SET name = 'steve_2' WHERE id = 2",
    ] {
        execute(&db, backend, sql, Vec::new()).await.unwrap();
    }
    Migrator::run(&db, system_clock())
        .await
        .expect("the renamed rows upgrade");
    assert_eq!(
        names_and_keys(&db, backend).await,
        [
            ("Steve".to_owned(), key("Steve")),
            ("steve_2".to_owned(), key("steve_2")),
            ("Notch".to_owned(), key("Notch")),
        ]
    );
    db.close().await.unwrap();
}

/// The migration's own check under its locks: names that differ only in case, stored after the
/// preflight ran, refuse it with the same report. SQLite and PostgreSQL roll the refused run back.
/// MySQL commits the added column on its own and keeps it; after the rename, the next run resumes
/// and finishes. MySQL holds such names only under a case-sensitive collation of `name` (its old
/// unique index refuses them under the default, case-insensitive one), so the MySQL run switches
/// the column to a binary collation first, as a database created that way would have it.
async fn exercise_fill_refusal(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    if backend == DbBackend::MySql {
        execute(
            &db,
            backend,
            "ALTER TABLE minecraft_profiles MODIFY name VARCHAR(16) \
             CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL",
            Vec::new(),
        )
        .await
        .expect("the name column should take a binary collation");
    }
    insert_user(&db, backend, 1, "owner").await;
    for (id, name) in [(1, "Steve"), (2, "steve"), (3, "Notch")] {
        insert_profile(&db, backend, id, name).await;
    }

    let Err(error) = Migrator::run(&db, system_clock()).await else {
        panic!("names that differ only in case must refuse the name key migration");
    };
    let message = error.operator_detail().to_string();
    for expected in [
        ": id 1 (\"Steve\"), id 2 (\"steve\")\n",
        "UPDATE minecraft_profiles SET name = '<new name>' WHERE id = <id>;",
    ] {
        assert!(
            message.contains(expected),
            "{expected} missing from {message}"
        );
    }
    assert!(!message.contains("Notch"), "{message}");
    let column_left = SchemaManager::new(&db)
        .has_column("minecraft_profiles", "name_key")
        .await
        .unwrap();
    assert_eq!(
        column_left,
        backend == DbBackend::MySql,
        "only MySQL keeps the column of the refused run"
    );

    execute(
        &db,
        backend,
        "UPDATE minecraft_profiles SET name = 'steve_2' WHERE id = 2",
        Vec::new(),
    )
    .await
    .unwrap();
    Migrator::run(&db, system_clock())
        .await
        .expect("the renamed rows upgrade");
    assert_eq!(
        names_and_keys(&db, backend).await,
        [
            ("Steve".to_owned(), key("Steve")),
            ("steve_2".to_owned(), key("steve_2")),
            ("Notch".to_owned(), key("Notch")),
        ]
    );
    db.close().await.unwrap();
}

/// On MySQL each DDL statement commits on its own, so a failed run can leave the key column
/// behind, its keys unfilled or wrong. The next run resumes: it keeps the column, writes every key
/// (the wrong one too) and finishes.
async fn exercise_resume(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    insert_user(&db, backend, 1, "owner").await;
    for (id, name) in [(1, "Steve"), (2, "alex_2")] {
        insert_profile(&db, backend, id, name).await;
    }
    let column_type = match backend {
        DbBackend::MySql => "BINARY(16)",
        DbBackend::Postgres => "BYTEA",
        _ => "BLOB",
    };
    execute(
        &db,
        backend,
        &format!("ALTER TABLE minecraft_profiles ADD COLUMN name_key {column_type} NULL"),
        Vec::new(),
    )
    .await
    .expect("the half-applied column should add");
    execute(
        &db,
        backend,
        "UPDATE minecraft_profiles SET name_key = ? WHERE id = 1",
        vec![key("Herobrine").into()],
    )
    .await
    .expect("a wrong key should store");

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;

    assert_eq!(
        names_and_keys(&db, backend).await,
        [
            ("Steve".to_owned(), key("Steve")),
            ("alex_2".to_owned(), key("alex_2")),
        ]
    );
    assert!(
        SchemaManager::new(&db)
            .has_index("minecraft_profiles", NAME_KEY_UNIQUE)
            .await
            .unwrap()
    );
    if backend != DbBackend::Sqlite {
        assert!(
            name_key_not_null(&db, backend).await,
            "the resumed run makes the key required"
        );
    }
    db.close().await.unwrap();
}

/// The key index is created last, so its presence means a finished run: a run that finds it
/// returns at once and touches nothing, even a key it would rewrite. (A finished run whose ledger
/// entry is missing, for example after a restore of the ledger alone.)
async fn exercise_finished_run(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    insert_user(&db, backend, 1, "owner").await;
    for (id, name) in [(1, "Steve"), (2, "alex_2")] {
        insert_profile(&db, backend, id, name).await;
    }
    let column_type = match backend {
        DbBackend::MySql => "BINARY(16)",
        DbBackend::Postgres => "BYTEA",
        _ => "BLOB",
    };
    execute(
        &db,
        backend,
        &format!("ALTER TABLE minecraft_profiles ADD COLUMN name_key {column_type} NULL"),
        Vec::new(),
    )
    .await
    .unwrap();
    for (id, name) in [(1_i64, "Herobrine"), (2_i64, "alex_2")] {
        execute(
            &db,
            backend,
            "UPDATE minecraft_profiles SET name_key = ? WHERE id = ?",
            vec![key(name).into(), id.into()],
        )
        .await
        .unwrap();
    }
    execute(
        &db,
        backend,
        &format!("CREATE UNIQUE INDEX {NAME_KEY_UNIQUE} ON minecraft_profiles (name_key)"),
        Vec::new(),
    )
    .await
    .unwrap();

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;

    assert_eq!(
        names_and_keys(&db, backend).await,
        [
            ("Steve".to_owned(), key("Herobrine")),
            ("alex_2".to_owned(), key("alex_2")),
        ],
        "a finished run is not repeated"
    );
    db.close().await.unwrap();
}

fn sqlite_url(label: &str) -> (String, String) {
    let path = format!(
        "/tmp/asteryggdrasil-player-names-{label}-{}.db",
        uuid::Uuid::new_v4()
    );
    (format!("sqlite://{path}?mode=rwc"), path)
}

#[actix_web::test]
async fn sqlite_name_keys_fill_and_hold_the_unique_index() {
    let (url, path) = sqlite_url("fill");
    exercise_fill(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_name_keys_fill_and_hold_the_unique_index() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_fill(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn mysql_name_keys_fill_and_hold_the_unique_index() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_fill(&url, DbBackend::MySql).await;
}

#[actix_web::test]
async fn sqlite_case_only_duplicates_refuse_the_upgrade_with_the_login_conflicts() {
    let (url, path) = sqlite_url("preflight");
    exercise_preflight_refusal(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_case_only_duplicates_refuse_the_upgrade_with_the_login_conflicts() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_preflight_refusal(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn sqlite_case_only_duplicates_refuse_the_name_key_fill() {
    let (url, path) = sqlite_url("fill-refusal");
    exercise_fill_refusal(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_case_only_duplicates_refuse_the_name_key_fill() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_fill_refusal(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn sqlite_name_key_migration_resumes_a_half_applied_run() {
    let (url, path) = sqlite_url("resume");
    exercise_resume(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_name_key_migration_resumes_a_half_applied_run() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_resume(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn mysql_name_key_migration_resumes_a_half_applied_run() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_resume(&url, DbBackend::MySql).await;
}

#[actix_web::test]
async fn mysql_case_only_duplicates_refuse_the_name_key_fill_and_resume_after_the_rename() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_fill_refusal(&url, DbBackend::MySql).await;
}

#[actix_web::test]
async fn sqlite_name_key_migration_skips_a_finished_run() {
    let (url, path) = sqlite_url("finished");
    exercise_finished_run(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_name_key_migration_skips_a_finished_run() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_finished_run(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn mysql_name_key_migration_skips_a_finished_run() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_finished_run(&url, DbBackend::MySql).await;
}
