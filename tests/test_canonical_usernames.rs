//! `m20261209_000002_canonical_logins` (Forge's `CanonicalColumns`) on SQLite, PostgreSQL and
//! MySQL: stored usernames and email addresses take their canonical form, values that collide
//! once canonical or do not parse refuse the upgrade without changing anything (the preflight
//! refuses before any DDL of the upgrade), and MySQL compares the columns byte for byte.

#[macro_use]
mod common;

use aster_forge_db::ExecuteSql;
use aster_yggdrasil_migration::{Migrator, MigratorTrait, SchemaManager};
use common::clock::{system_clock, wall_now};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};

const MIGRATION: &str = "m20261209_000002_canonical_logins";
/// The preflight that checks the same declaration before any DDL of the upgrade.
const PREFLIGHT: &str = "m20261128_000001_require_canonical_logins";

/// The `MySQL` columns the migration makes byte-exact, with the definition they had before.
const MYSQL_FOLDING_COLUMNS: [(&str, &str); 4] = [
    (
        "users",
        "username varchar(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci NOT NULL",
    ),
    (
        "users",
        "email varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci NOT NULL",
    ),
    (
        "users",
        "pending_email varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci NULL",
    ),
    (
        "user_invitations",
        "email varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci NOT NULL",
    ),
];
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

/// Migrates everything, then takes the canonicalization back out of the ledger (and, on MySQL,
/// gives the columns their earlier case-folding collation), so the next run applies it to the
/// rows a test inserts.
async fn migrate_to_before(db: &DatabaseConnection, backend: DbBackend) {
    Migrator::run(db, system_clock())
        .await
        .expect("migrations should apply");
    db.execute_sql(&format!(
        "DELETE FROM seaql_migrations WHERE version = '{MIGRATION}'"
    ))
    .await
    .unwrap();
    if backend == DbBackend::MySql {
        for (table, definition) in MYSQL_FOLDING_COLUMNS {
            db.execute_sql(&format!("ALTER TABLE {table} MODIFY {definition}"))
                .await
                .unwrap();
        }
    }
}

/// A user row as an older release could store it.
struct StoredUser<'a> {
    username: &'a str,
    email: &'a str,
    pending_email: Option<&'a str>,
}

async fn insert_user(
    db: &DatabaseConnection,
    backend: DbBackend,
    index: u32,
    user: &StoredUser<'_>,
) {
    let sql = match backend {
        DbBackend::Postgres => {
            "INSERT INTO users (id, public_uuid, username, email, pending_email, password_hash, \
             role, status, session_version, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, 'hash', 'user', 'active', 1, $6, $7)"
        }
        _ => {
            "INSERT INTO users (id, public_uuid, username, email, pending_email, password_hash, \
             role, status, session_version, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, 'hash', 'user', 'active', 1, ?, ?)"
        }
    };
    let now = wall_now();
    db.execute_raw(Statement::from_sql_and_values(
        backend,
        sql,
        [
            i64::from(index).into(),
            uuid::Uuid::new_v4().simple().to_string().into(),
            user.username.into(),
            user.email.into(),
            user.pending_email.map(str::to_owned).into(),
            now.into(),
            now.into(),
        ],
    ))
    .await
    .expect("user row should insert");
}

async fn insert_invitation(db: &DatabaseConnection, backend: DbBackend, inviter: u32, email: &str) {
    let sql = match backend {
        DbBackend::Postgres => {
            "INSERT INTO user_invitations (email, token_hash, status, invited_by, expires_at, \
             created_at, updated_at) VALUES ($1, $2, 'pending', $3, $4, $5, $6)"
        }
        _ => {
            "INSERT INTO user_invitations (email, token_hash, status, invited_by, expires_at, \
             created_at, updated_at) VALUES (?, ?, 'pending', ?, ?, ?, ?)"
        }
    };
    let now = wall_now();
    db.execute_raw(Statement::from_sql_and_values(
        backend,
        sql,
        [
            email.into(),
            format!("hash-{}", uuid::Uuid::new_v4().simple()).into(),
            i64::from(inviter).into(),
            now.into(),
            now.into(),
            now.into(),
        ],
    ))
    .await
    .expect("invitation row should insert");
}

async fn strings(db: &DatabaseConnection, backend: DbBackend, sql: &str) -> Vec<Option<String>> {
    db.query_all_raw(Statement::from_string(backend, sql))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index::<Option<String>>(0).unwrap())
        .collect()
}

async fn usernames(db: &DatabaseConnection, backend: DbBackend) -> Vec<String> {
    strings(db, backend, "SELECT username FROM users ORDER BY id")
        .await
        .into_iter()
        .map(Option::unwrap)
        .collect()
}

async fn applied(db: &DatabaseConnection, backend: DbBackend) -> bool {
    !db.query_all_raw(Statement::from_string(
        backend,
        format!("SELECT version FROM seaql_migrations WHERE version = '{MIGRATION}'"),
    ))
    .await
    .unwrap()
    .is_empty()
}

fn some(values: &[&str]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| Some((*value).to_owned()))
        .collect()
}

async fn exercise_canonicalization(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_to_before(&db, backend).await;
    let users = [
        StoredUser {
            username: "Alice-01",
            email: "Alice@Example.COM",
            pending_email: Some(" New@Example.com "),
        },
        StoredUser {
            username: "bob_02",
            email: "bob@example.com",
            pending_email: None,
        },
        StoredUser {
            username: "CAROL",
            email: "carol@B\u{00FC}cher.example",
            pending_email: Some("new@example.com"),
        },
    ];
    for (index, user) in (1..).zip(&users) {
        insert_user(&db, backend, index, user).await;
    }
    insert_invitation(&db, backend, 1, "Invitee@Example.com").await;

    Migrator::run(&db, system_clock())
        .await
        .expect("the migration should apply");

    assert_eq!(
        usernames(&db, backend).await,
        ["alice-01", "bob_02", "carol"]
    );
    assert_eq!(
        strings(&db, backend, "SELECT email FROM users ORDER BY id").await,
        some(&[
            "alice@example.com",
            "bob@example.com",
            "carol@b\u{00FC}cher.example"
        ])
    );
    assert_eq!(
        strings(&db, backend, "SELECT pending_email FROM users ORDER BY id").await,
        [
            Some("new@example.com".to_owned()),
            None,
            Some("new@example.com".to_owned())
        ],
        "pending addresses may repeat"
    );
    assert_eq!(
        strings(&db, backend, "SELECT email FROM user_invitations").await,
        some(&["invitee@example.com"])
    );
    if backend == DbBackend::MySql {
        let collations = strings(
            &db,
            backend,
            "SELECT COLLATION_NAME FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = DATABASE() AND ((TABLE_NAME = 'users' \
             AND COLUMN_NAME IN ('username', 'email', 'pending_email')) \
             OR (TABLE_NAME = 'user_invitations' AND COLUMN_NAME = 'email'))",
        )
        .await;
        assert_eq!(collations, some(&["utf8mb4_0900_bin"; 4]));
    }
    // The unique indexes still hold, byte for byte.
    for update in [
        "UPDATE users SET username = 'alice-01' WHERE username = 'carol'",
        "UPDATE users SET email = 'alice@example.com' WHERE username = 'carol'",
    ] {
        let duplicate = db
            .execute_raw(Statement::from_string(backend, update))
            .await;
        assert!(duplicate.is_err(), "{update} must violate a unique index");
    }
    // A rerun finds everything canonical.
    db.execute_sql(&format!(
        "DELETE FROM seaql_migrations WHERE version = '{MIGRATION}'"
    ))
    .await
    .unwrap();
    Migrator::run(&db, system_clock())
        .await
        .expect("a rerun should apply");
    assert_eq!(
        usernames(&db, backend).await,
        ["alice-01", "bob_02", "carol"]
    );
    db.close().await.unwrap();
}

/// Usernames and addresses differing only in case can only exist where the old columns compared
/// case-sensitively (SQLite and PostgreSQL); MySQL's case-folding unique indexes never allowed
/// them. A value that does not parse is refused on every backend.
async fn exercise_refusal(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_to_before(&db, backend).await;
    for (index, user) in (1..).zip([
        StoredUser {
            username: "Alice",
            email: "alice@example.com",
            pending_email: None,
        },
        StoredUser {
            username: "alice",
            email: "ALICE2@example.com",
            pending_email: None,
        },
        StoredUser {
            username: "Bob-1",
            email: "Alice2@Example.com",
            pending_email: Some("not an address"),
        },
    ]) {
        insert_user(&db, backend, index, &user).await;
    }

    let Err(error) = Migrator::run(&db, system_clock()).await else {
        panic!("colliding and unparsable values must refuse the migration");
    };
    let message = error.operator_detail().to_string();
    for expected in [
        "users.username \"alice\" is the canonical value of key 1 (\"Alice\"), key 2 (\"alice\")",
        "users.email \"alice2@example.com\" is the canonical value of key 2 (\"ALICE2@example.com\"), key 3 (\"Alice2@Example.com\")",
        "users.pending_email of key 3: \"not an address\" does not parse or fit",
        "no row was rewritten",
        "UPDATE users SET username = '<new username>' WHERE id = <key>;",
        "DELETE FROM user_invitations WHERE id = <key>;",
    ] {
        assert!(
            message.contains(expected),
            "{expected} missing from {message}"
        );
    }
    assert!(!message.contains("bob-1"), "{message}");
    assert_eq!(usernames(&db, backend).await, ["Alice", "alice", "Bob-1"]);
    assert!(!applied(&db, backend).await);

    // Once the operator fixes the listed rows, the upgrade goes through.
    for fix in [
        "UPDATE users SET username = 'alice2' WHERE id = 2",
        "UPDATE users SET email = 'bob@example.com', pending_email = NULL WHERE id = 3",
    ] {
        db.execute_sql(fix).await.unwrap();
    }
    Migrator::run(&db, system_clock())
        .await
        .expect("the migration should apply");
    assert_eq!(usernames(&db, backend).await, ["alice", "alice2", "bob-1"]);
    db.close().await.unwrap();
}

/// Applies the migrations the previous release had, stopping right before the preflight: the
/// schema an operator upgrades from.
async fn migrate_to_previous_release(db: &DatabaseConnection) {
    let steps = Migrator::migrations()
        .iter()
        .position(|migration| migration.name() == PREFLIGHT)
        .expect("the preflight is registered");
    common::migrator::migrate_through(db, u32::try_from(steps).unwrap())
        .await
        .expect("the previous release's migrations should apply");
}

/// Upgrading a database whose username has no canonical form (a 3-character name an older
/// external-auth provisioning stored) is refused by the preflight before any DDL of the
/// upgrade: the tables and indexes the upgrade drops are still there, no migration of the
/// upgrade is recorded, and the stored values are untouched, so the old release still runs.
async fn exercise_preflight_refusal(database_url: &str, backend: DbBackend) {
    let db = connect(database_url, backend).await;
    migrate_to_previous_release(&db).await;
    let ledger_before = strings(
        &db,
        backend,
        "SELECT version FROM seaql_migrations ORDER BY version",
    )
    .await;
    insert_user(
        &db,
        backend,
        1,
        &StoredUser {
            username: "Abc",
            email: "abc@example.com",
            pending_email: Some("New@Example.com"),
        },
    )
    .await;

    let Err(error) = Migrator::run(&db, system_clock()).await else {
        panic!("a username outside the policy must refuse the upgrade");
    };
    let message = error.operator_detail().to_string();
    for expected in [
        "users.username of key 1: \"Abc\" does not parse or fit",
        "UPDATE users SET username = '<new username>' WHERE id = <key>;",
    ] {
        assert!(
            message.contains(expected),
            "{expected} missing from {message}"
        );
    }

    let manager = SchemaManager::new(&db);
    assert!(
        manager
            .has_table("contact_verification_tokens")
            .await
            .unwrap()
    );
    assert!(
        manager
            .has_index("users", "idx_users_pending_email")
            .await
            .unwrap()
    );
    assert_eq!(
        strings(
            &db,
            backend,
            "SELECT version FROM seaql_migrations ORDER BY version"
        )
        .await,
        ledger_before,
        "no migration of the upgrade is recorded"
    );
    assert_eq!(usernames(&db, backend).await, ["Abc"]);
    assert_eq!(
        strings(&db, backend, "SELECT pending_email FROM users").await,
        some(&["New@Example.com"])
    );
    if backend == DbBackend::MySql {
        let collation = strings(
            &db,
            backend,
            "SELECT COLLATION_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() \
             AND TABLE_NAME = 'users' AND COLUMN_NAME = 'username'",
        )
        .await;
        assert_ne!(
            collation,
            some(&["utf8mb4_0900_bin"]),
            "the collation is unchanged"
        );
    }

    // Renamed, the upgrade goes through.
    db.execute_sql("UPDATE users SET username = 'abcd' WHERE id = 1")
        .await
        .unwrap();
    Migrator::run(&db, system_clock())
        .await
        .expect("the upgrade should apply");
    assert_eq!(usernames(&db, backend).await, ["abcd"]);
    assert!(
        !manager
            .has_table("contact_verification_tokens")
            .await
            .unwrap()
    );
    db.close().await.unwrap();
}

fn sqlite_url(label: &str) -> (String, String) {
    let path = format!(
        "/tmp/asteryggdrasil-canonical-usernames-{label}-{}.db",
        uuid::Uuid::new_v4()
    );
    (format!("sqlite://{path}?mode=rwc"), path)
}

#[actix_web::test]
async fn sqlite_usernames_and_addresses_become_canonical() {
    let (url, path) = sqlite_url("lower");
    exercise_canonicalization(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn sqlite_colliding_or_unparsable_values_refuse_the_upgrade() {
    let (url, path) = sqlite_url("collide");
    exercise_refusal(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_usernames_and_addresses_become_canonical() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_canonicalization(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn postgres_colliding_or_unparsable_values_refuse_the_upgrade() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_refusal(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn mysql_usernames_and_addresses_become_canonical_and_byte_exact() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_canonicalization(&url, DbBackend::MySql).await;
}

#[actix_web::test]
async fn sqlite_preflight_refuses_before_any_upgrade_ddl() {
    let (url, path) = sqlite_url("preflight");
    exercise_preflight_refusal(&url, DbBackend::Sqlite).await;
    let _ = tokio::fs::remove_file(path).await;
}

#[actix_web::test]
async fn postgres_preflight_refuses_before_any_upgrade_ddl() {
    let url = common::empty_postgres_test_database_url().await;
    exercise_preflight_refusal(&url, DbBackend::Postgres).await;
}

#[actix_web::test]
async fn mysql_preflight_refuses_before_any_upgrade_ddl() {
    let url = common::empty_mysql_test_database_url().await;
    exercise_preflight_refusal(&url, DbBackend::MySql).await;
}

/// Usernames and addresses are stored canonical in byte-exact columns (`utf8mb4_0900_bin` on
/// MySQL, where `LIKE` follows the column's collation); the admin user search still ignores
/// the keyword's letter case. Runs on the configured backend.
#[actix_web::test]
async fn admin_user_search_ignores_letter_case() {
    use aster_yggdrasil::db::repository::user_repo::{self, AdminUserFilters};
    use aster_yggdrasil_model::types::user::UserRole;

    let state = common::setup().await;
    let created = user_repo::create(
        state.writer_db(),
        wall_now(),
        "casefinder",
        "case.finder@example.com",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    for keyword in ["CaseFinder", "SEFIN", "Case.Finder@EXAMPLE", "example.COM"] {
        let page = user_repo::list_admin_cursor(
            state.writer_db(),
            AdminUserFilters {
                keyword: Some(keyword.to_owned()),
                ..AdminUserFilters::default()
            },
            100,
            None,
        )
        .await
        .unwrap();
        let ids: Vec<i64> = page.items.iter().map(|user| user.id).collect();
        assert_eq!(ids, [created.id], "{keyword:?}");
    }
}
