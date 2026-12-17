//! End-to-end database migration tests against the shipped CLI binary.

#![cfg(feature = "operations-cli")]

#[macro_use]
mod common;

use std::process::{Command, Output, Stdio};

use aster_forge_db::ExecuteSql as _;
use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, FromQueryResult, Statement};
use serde_json::Value;

const TABLES: &[&str] = &[
    "aster_forge_system_config",
    "aster_forge_runtime_leases",
    "aster_forge_scheduled_tasks",
    "aster_forge_scheduled_task_events",
    "aster_forge_tasks",
    "aster_forge_task_lanes",
    "aster_forge_mail_outbox",
    "aster_forge_audit_logs",
    "aster_forge_auth_accounts",
    "aster_forge_auth_first_account",
    "aster_forge_auth_sessions",
    "aster_forge_auth_pending_sign_ins",
    "aster_forge_auth_username_holds",
    "aster_forge_auth_verification_tokens",
    "aster_forge_auth_verification_cooldowns",
    "aster_forge_auth_invitations",
    "aster_forge_external_auth_identities",
    "aster_forge_external_auth_login_flows",
    "aster_forge_external_auth_pending_flows",
    "account_profiles",
    "auth_session_extras",
    "yggdrasil_session_extras",
    "external_auth_providers",
    "passkeys",
    "user_operator_scopes",
    "user_bans",
    "user_ban_events",
    "minecraft_profiles",
    "minecraft_texture_blobs",
    "minecraft_textures",
    "wardrobe_items",
    "texture_library_rounds",
    "minecraft_texture_tags",
    "minecraft_profile_textures",
    "minecraft_texture_tag_bindings",
    "minecraft_texture_reports",
    "yggdrasil_session_forward_servers",
];

/// The newest product migration; deleting its ledger row models a target
/// whose schema history is behind the binary without any rollback.
fn latest_migration_version() -> String {
    use aster_yggdrasil_migration::MigratorTrait;
    aster_yggdrasil_migration::Migrator::migrations()
        .last()
        .unwrap()
        .name()
        .to_string()
}

async fn assert_all_table_values(db: &DatabaseConnection, expected_users: usize) {
    let (_guard, reference_url) = temp_sqlite_url("migration-reference");
    let reference = seed_database(&reference_url, expected_users).await;
    let tables = reference.query_all_raw(Statement::from_string(sea_orm::DbBackend::Sqlite,
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT GLOB 'sqlite_*' AND name NOT IN ('seaql_migrations', 'aster_forge_migrations', 'm20261129_stage') ORDER BY name"
    )).await.unwrap();
    let discovered: std::collections::BTreeSet<String> = tables
        .iter()
        .map(|row| row.try_get_by_index::<String>(0).unwrap())
        // FTS search tables are derived state the target rebuilds itself.
        .filter(|name| !aster_yggdrasil_migration::texture_search::is_sqlite_search_table(name))
        .collect();
    assert_eq!(
        discovered,
        TABLES
            .iter()
            .map(|table| table.to_string())
            .collect::<std::collections::BTreeSet<_>>(),
        "fixture must cover every schema table"
    );
    for table in TABLES {
        let expected = table_snapshot(&reference, table).await;
        assert!(!expected.is_empty(), "{table} must have a nonempty fixture");
        assert_eq!(
            table_snapshot(db, table).await,
            expected,
            "all persisted columns of {table} must survive migration"
        );
    }
    reference.close().await.unwrap();
}

async fn table_snapshot(db: &DatabaseConnection, table: &str) -> Vec<Value> {
    let backend = db.get_database_backend();
    let quote = if backend == sea_orm::DbBackend::MySql {
        '`'
    } else {
        '"'
    };
    let rows = db
        .query_all_raw(Statement::from_string(
            backend,
            format!("SELECT * FROM {quote}{table}{quote}"),
        ))
        .await
        .unwrap();
    let mut values: Vec<_> = rows
        .iter()
        .map(|row| {
            let mut value = Value::from_query_result(row, "").unwrap();
            for (key, cell) in value.as_object_mut().unwrap() {
                if cell.is_boolean() {
                    *cell = Value::from(i64::from(cell.as_bool().unwrap()));
                } else if (key.ends_with("_at") || key == "held_until") && !cell.is_null() {
                    let raw = cell.as_str().expect("timestamp should serialize as text");
                    let instant = DateTime::parse_from_rfc3339(raw)
                        .map(|dt| dt.with_timezone(&Utc))
                        .or_else(|_| {
                            chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f")
                                .map(|dt| dt.and_utc())
                        })
                        .expect("timestamp should decode to an instant");
                    *cell = Value::from(instant.to_rfc3339());
                } else if let Some(bytes) = binary_cell(cell) {
                    *cell = Value::from(hex::encode(bytes));
                }
            }
            value
        })
        .collect();
    values.sort_by_key(Value::to_string);
    values
}

/// The bytes of a binary cell, as each backend's JSON decoding gives them: an array of byte
/// numbers from SQLite and MySQL, and on PostgreSQL a UUID for 16 bytes (sea-orm tries `uuid`
/// before bytes on `bytea`). The product stores UUIDs as undashed text, so a dashed UUID can only
/// be such a cell. Compared as hex, a binary cell is equal across backends.
fn binary_cell(cell: &Value) -> Option<Vec<u8>> {
    match cell {
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_u64().and_then(|byte| u8::try_from(byte).ok()))
            .collect(),
        Value::String(text) if text.len() == 36 => uuid::Uuid::try_parse(text)
            .ok()
            .map(|uuid| uuid.as_bytes().to_vec()),
        _ => None,
    }
}

/// Every `sqlite_schema` row (tables, indexes, triggers, views) of a SQLite
/// database, so rejection tests can prove no DDL ran at all.
async fn sqlite_schema_snapshot(db: &DatabaseConnection) -> Vec<Value> {
    assert_eq!(db.get_database_backend(), sea_orm::DbBackend::Sqlite);
    let rows: Vec<Value> = db
        .query_all_raw(Statement::from_string(
            sea_orm::DbBackend::Sqlite,
            "SELECT type, name, tbl_name, rootpage, sql FROM sqlite_schema ORDER BY type, name",
        ))
        .await
        .unwrap()
        .iter()
        .map(|row| Value::from_query_result(row, "").unwrap())
        .collect();
    assert!(
        rows.iter().any(|row| row["name"] == "minecraft_textures"),
        "schema snapshot must cover product tables"
    );
    rows
}

fn cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aster_yggdrasil"));
    isolate_cli_environment(&mut command);
    command
}

fn isolate_cli_environment(command: &mut Command) {
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("ASTER_")
        {
            command.env_remove(key);
        }
    }
    // The target's migrations seal with the instance's master key, the one the tests' databases
    // use.
    command
        .env("NO_COLOR", "1")
        .env_remove("CLICOLOR_FORCE")
        .env("ASTER_CLI_MASTER_KEY", common::TEST_MASTER_KEY);
}

fn run_cli(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = cli();
    command.args(args).stdin(Stdio::null());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("migration CLI should spawn")
}

fn temp_sqlite_url(label: &str) -> (aster_forge_utils::raii::TempDirGuard, String) {
    let root =
        std::env::temp_dir().join(format!("asteryggdrasil-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("migration fixture directory should create");
    let guard = aster_forge_utils::raii::TempDirGuard::new(root.clone(), "database migration E2E");
    let path = root.join("database.db");
    let encoded = url::Url::from_file_path(&path).unwrap();
    let url = format!("sqlite://{}?mode=rwc", encoded.path());
    (guard, url)
}

fn sqlite_file_path(url: &str) -> std::path::PathBuf {
    let raw = url
        .strip_prefix("sqlite://")
        .unwrap()
        .split('?')
        .next()
        .unwrap();
    std::path::PathBuf::from(urlencoding::decode(raw).unwrap().as_ref())
}

async fn migrated_database(url: &str) -> DatabaseConnection {
    let db = Database::connect(url)
        .await
        .expect("migration fixture database should connect");
    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .expect("migration fixture schema should initialize");
    db
}

/// One Forge account row, as the account import leaves it: username and address canonical, the
/// address proven, the public id a v4 UUID in 32 lowercase hex digits.
fn account_sql(id: usize, username: &str, now: &str) -> String {
    format!(
        "INSERT INTO aster_forge_auth_accounts (id, public_id, username, email, email_standing, email_proven_at, password_hash, status, session_version, must_change_password, access_review_due, pending_email, created_at, updated_at) VALUES ({id}, '{id:012x}4000{:04x}{id:012x}', '{username}', '{username}@example.test', 'proven', '{now}', 'argon2-fixture', 'active', 1, FALSE, FALSE, NULL, '{now}', '{now}')",
        0x8000
    )
}

async fn seed_database(url: &str, user_count: usize) -> DatabaseConnection {
    let db = migrated_database(url).await;
    let now = "2026-11-28T09:02:03.123456+08:00";
    for id in 1..=user_count {
        db.execute_unprepared_sql(&account_sql(id, &format!("migration-user-{id}"), now), None)
            .await
            .expect("fixture account should insert");
        let display_name = if id == 1 {
            "'迁移测试用户'"
        } else {
            "NULL"
        };
        db.execute_unprepared_sql(&format!(
            "INSERT INTO account_profiles (id, role, display_name, avatar_source, avatar_version, created_at, updated_at) VALUES ({id}, 'user', {display_name}, 'none', 0, '{now}', '{now}')"
        ), None)
        .await
        .expect("fixture account profile should insert");
    }

    if user_count > 0 {
        // The name key is bytes, written as a hex literal in each backend's syntax.
        let key = hex::encode(
            aster_yggdrasil::db::repository::minecraft_profile_repo::name_key("MigratedPlayer")
                .as_bytes(),
        );
        let key = if db.get_database_backend() == sea_orm::DbBackend::Postgres {
            format!("decode('{key}', 'hex')")
        } else {
            format!("X'{key}'")
        };
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_profiles (id, user_id, uuid, name, name_key, texture_model, uploadable_textures, created_at, updated_at) VALUES (7, 1, 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'MigratedPlayer', {key}, 'default', 'skin,cape', '{now}', '{now}')"
        ), None)
        .await
        .expect("Minecraft profile fixture should insert");
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_texture_blobs (id, hash, active_hash, storage_key, mime_type, file_size, ref_count, state, created_at, updated_at) VALUES (1, '0123456789abcdef', '0123456789abcdef', 'textures/0123456789abcdef.png', 'image/png', 4096, 1, 'active', '{now}', '{now}')"
        ), None)
        .await
        .expect("texture blob fixture should insert");
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_textures (id, user_id, blob_id, texture_type, width, height, texture_model, visibility, created_at, updated_at) VALUES (11, 1, 1, 'skin', 64, 64, 'default', 'private', '{now}', '{now}')"
        ), None)
        .await
        .expect("texture metadata fixture should insert");
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_profile_textures (id, profile_id, texture_id, texture_type, created_at, updated_at) VALUES (13, 7, 11, 'skin', '{now}', '{now}')"
        ), None)
        .await
        .expect("profile texture binding fixture should insert");
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_texture_tags (id, name, normalized_name, color, sort_order, created_at, updated_at) VALUES (17, '像素风', '像素风', '#64748b', 1, '{now}', '{now}')"
        ), None)
        .await
        .expect("texture tag fixture should insert");
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_texture_tag_bindings (id, texture_id, tag_id, created_at) VALUES (19, 11, 17, '{now}')"
        ), None)
        .await
        .expect("texture tag binding fixture should insert");
        for statement in include_str!("fixtures/database_migration.sql")
            .replace("{now}", now)
            .split(';')
        {
            if !statement.trim().is_empty() {
                db.execute_unprepared_sql(statement, None)
                    .await
                    .expect("full-table fixture should insert");
            }
        }
    }
    db
}

async fn assert_migrated_product_rows(url: &str, expected_users: usize) {
    let db = Database::connect(url)
        .await
        .expect("migrated target should connect");
    let backend = db.get_database_backend();
    assert_all_table_values(&db, expected_users).await;
    let user_count_sql = match backend {
        sea_orm::DbBackend::Sqlite => {
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'account_profiles'"
        }
        sea_orm::DbBackend::Postgres => {
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = 'account_profiles'"
        }
        sea_orm::DbBackend::MySql => {
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = 'account_profiles'"
        }
        _ => panic!("unexpected test database backend"),
    };
    let schema_initialized: i64 = db
        .query_one_raw(Statement::from_string(backend, user_count_sql))
        .await
        .expect("target schema should query")
        .expect("target schema query should return a row")
        .try_get_by_index(0)
        .expect("target schema count should decode");
    assert_eq!(
        schema_initialized, 1,
        "apply should initialize target schema before copying rows"
    );
    let users: i64 = db
        .query_one_raw(Statement::from_string(
            backend,
            "SELECT COUNT(*) FROM aster_forge_auth_accounts",
        ))
        .await
        .expect("users should query")
        .expect("users count should return a row")
        .try_get_by_index(0)
        .expect("users count should decode");
    assert_eq!(users, i64::try_from(expected_users).unwrap());

    if expected_users > 0 {
        let row = db
            .query_one_raw(Statement::from_string(
                backend,
                "SELECT u.username, p.display_name, p.created_at, b.storage_key \
                 FROM aster_forge_auth_accounts u JOIN account_profiles p ON p.id = u.id \
                 JOIN minecraft_textures t ON t.user_id = u.id \
                 JOIN minecraft_texture_blobs b ON b.id = t.blob_id WHERE u.id = 1",
            ))
            .await
            .expect("migrated rows should query")
            .expect("migrated rows should exist");
        let username: String = row.try_get_by_index(0).expect("username should decode");
        let display_name: String = row.try_get_by_index(1).expect("display name should decode");
        let created_at: DateTime<Utc> = row.try_get_by_index(2).expect("timestamp should decode");
        let storage_key: String = row.try_get_by_index(3).expect("storage key should decode");
        assert_eq!(username, "migration-user-1");
        assert_eq!(display_name, "迁移测试用户");
        assert_eq!(created_at.to_rfc3339(), "2026-11-28T01:02:03.123456+00:00");
        assert_eq!(storage_key, "textures/0123456789abcdef.png");

        let relations = db
            .query_one_raw(Statement::from_string(
                backend,
                "SELECT COUNT(*) FROM minecraft_profile_textures b \
                 JOIN minecraft_texture_tag_bindings tb ON tb.texture_id = b.texture_id \
                 JOIN yggdrasil_session_extras yt ON yt.selected_profile_id = b.profile_id",
            ))
            .await
            .expect("related migration rows should query")
            .expect("relation count should return one row");
        let relation_count: i64 = relations
            .try_get_by_index(0)
            .expect("relation count should decode");
        assert_eq!(relation_count, 1);
    }
    db.execute_unprepared_sql("INSERT INTO aster_forge_auth_accounts (public_id, username, email, email_standing, email_proven_at, password_hash, status, session_version, must_change_password, access_review_due, created_at, updated_at) SELECT 'ffffffffffff4fff8fffffffffffffff', 'sequence-probe', 'probe@example.test', email_standing, email_proven_at, password_hash, status, session_version, must_change_password, access_review_due, created_at, updated_at FROM aster_forge_auth_accounts WHERE id=1", None)
        .await.expect("auto-increment should work after explicit-ID copy");
    let probe = db
        .query_one_raw(Statement::from_string(
            backend,
            "SELECT id FROM aster_forge_auth_accounts WHERE username='sequence-probe'",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index::<i64>(0)
        .unwrap();
    assert!(
        probe > i64::try_from(expected_users).unwrap(),
        "sequence must advance beyond copied IDs"
    );
    db.execute_unprepared_sql(
        "DELETE FROM aster_forge_auth_accounts WHERE username='sequence-probe'",
        None,
    )
    .await
    .unwrap();
    db.close()
        .await
        .expect("verification connection should close");
}

async fn run_migration(source: &str, target: &str, extra_env: &[(&str, &str)]) -> Output {
    let mut args = vec![
        "database-migrate",
        "--source-database-url",
        source,
        "--target-database-url",
        target,
        "--output-format",
        "json",
    ];
    args.push("--yes");
    run_cli(&args, extra_env)
}

fn assert_ready_report(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let data = &report["data"];
    assert_eq!(data["ready_to_cutover"], true, "{data:#}");
    assert_eq!(data["totals"]["tables"], TABLES.len());
    assert_eq!(data["verification"]["checked"], true);
    assert_eq!(data["verification"]["constraint_checks_performed"], true);
    assert!(
        data["verification"]["checked_unique_constraints"]
            .as_u64()
            .unwrap()
            > 27
    );
    assert!(
        data["verification"]["checked_foreign_keys"]
            .as_u64()
            .unwrap()
            > 0
    );
    for key in [
        "count_mismatches",
        "unique_conflicts",
        "foreign_key_violations",
        "missing_columns",
        "missing_unique_constraints",
        "missing_foreign_keys",
    ] {
        assert_eq!(data["verification"][key], serde_json::json!([]));
    }
    let tables = data["tables"].as_array().unwrap();
    assert_eq!(
        tables.len(),
        TABLES.len(),
        "every table needs exactly one detail"
    );
    let names: std::collections::BTreeSet<_> = tables
        .iter()
        .map(|table| table["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, TABLES.iter().copied().collect());
    for table in tables {
        assert!(table["source_rows"].as_i64().unwrap() > 0);
        assert_eq!(table["source_rows"], table["target_rows"]);
    }
    report
}

#[test]
fn migration_help_hides_credentials_and_structured_errors_ignore_unusable_instance_paths() {
    let (guard, _) = temp_sqlite_url("migration-help");
    let blocked = guard.path().join("not-a-directory");
    std::fs::write(&blocked, b"blocked").unwrap();
    let output = cli()
        .args(["database-migrate", "--help"])
        .current_dir(guard.path())
        .env(
            "ASTER_CLI_SOURCE_DATABASE_URL",
            "mysql://private-user:private-password@db/source",
        )
        .env(
            "ASTER_CLI_TARGET_DATABASE_URL",
            "mysql://private-user:target-password@db/target",
        )
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    for arg in [
        "--source-database-url",
        "--target-database-url",
        "--dry-run",
        "--verify-only",
        "--yes",
        "--output-format",
    ] {
        assert!(help.contains(arg), "{help}");
    }
    assert!(!help.contains("private-password"));
    assert!(!help.contains("private-user"));
    assert!(help.contains("Database only"));
    let output = cli()
        .args([
            "--data-dir",
            blocked.to_str().unwrap(),
            "database-migrate",
            "--yes",
            "--output-format",
            "json",
        ])
        .env(
            "ASTER_CLI_SOURCE_DATABASE_URL",
            "mysql://private-user:private-password@127.0.0.1:1/source",
        )
        .env(
            "ASTER_CLI_TARGET_DATABASE_URL",
            "mysql://private-user:target-password@127.0.0.1:1/target",
        )
        .current_dir(guard.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["ok"], false);
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-password"));
    assert!(!guard.path().join("data").exists());
}

#[tokio::test]
async fn verify_only_is_read_only_and_detects_count_unique_and_foreign_key_conflicts() {
    let (_guard, source) = temp_sqlite_url("migration-verify-source");
    let (_guard2, target) = temp_sqlite_url("migration-verify-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let args = [
        "database-migrate",
        "--source-database-url",
        &source,
        "--target-database-url",
        &target,
        "--verify-only",
        "--output-format",
        "json",
    ];
    let path = sqlite_file_path(&target);
    let before = std::fs::read(&path).unwrap();
    assert_ready_report(&run_cli(&args, &[]));
    assert_eq!(before, std::fs::read(&path).unwrap());
    let db = Database::connect(&target).await.unwrap();
    for sql in [
        "PRAGMA foreign_keys=OFF",
        "UPDATE minecraft_profile_textures SET texture_id=99999",
        "DELETE FROM aster_forge_audit_logs",
    ] {
        db.execute_unprepared_sql(sql, None).await.unwrap();
    }
    db.close().await.unwrap();
    let output = run_cli(&args, &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    for key in ["count_mismatches", "foreign_key_violations"] {
        assert!(
            !report["data"]["verification"][key]
                .as_array()
                .unwrap()
                .is_empty(),
            "{key}: {report}"
        );
    }
    let mut human_args = args;
    *human_args.last_mut().unwrap() = "human";
    let human = run_cli(&human_args, &[]);
    assert!(human.status.success(), "{human:?}");
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("1 count mismatch(es)"), "{text}");
    assert!(text.contains("1 foreign-key violation(s)"), "{text}");
    assert!(!text.contains("not checked"), "{text}");
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("DROP INDEX idx_aster_forge_auth_accounts_username", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let missing_index = run_cli(&args, &[]);
    assert_missing_username_unique_index(&missing_index);
}

/// `--verify-only` after the account username index is dropped: the run succeeds
/// and reports exactly that unique constraint as missing, so cutover is blocked.
fn assert_missing_username_unique_index(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false, "{report}");
    assert_eq!(
        report["data"]["verification"]["missing_unique_constraints"],
        serde_json::json!(["aster_forge_auth_accounts.(username) unique"]),
        "{report}"
    );
}

#[tokio::test]
async fn failed_batch_rolls_back_rows_and_checkpoint_then_retries_from_durable_offset() {
    let (_guard, source) = temp_sqlite_url("migration-rollback-source");
    let (_guard2, target) = temp_sqlite_url("migration-rollback-target");
    seed_database(&source, 2).await.close().await.unwrap();
    let db = migrated_database(&target).await;
    db.execute_unprepared_sql("CREATE TRIGGER fail_second_user BEFORE INSERT ON aster_forge_auth_accounts WHEN NEW.id=2 BEGIN SELECT RAISE(ABORT, 'fixture rejected'); END", None).await.unwrap();
    let failed = run_migration(&source, &target, &[("ASTER_CLI_COPY_BATCH_SIZE", "2")]).await;
    assert!(!failed.status.success());
    let row = db.query_one_raw(Statement::from_string(db.get_database_backend(),
        "SELECT (SELECT COUNT(*) FROM aster_forge_auth_accounts), current_table_offset, copied_rows, status FROM aster_cli_database_migrations"
    )).await.unwrap().unwrap();
    // The accounts batch rolled back with its checkpoint; the Forge tables copied before the
    // accounts stay committed and counted.
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    assert_eq!(row.try_get_by_index::<i64>(1).unwrap(), 0);
    assert!(row.try_get_by_index::<i64>(2).unwrap() > 0);
    assert_eq!(row.try_get_by_index::<String>(3).unwrap(), "failed");
    db.execute_unprepared_sql("DROP TRIGGER fail_second_user", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let output = run_migration(&source, &target, &[]).await;
    let report = assert_ready_report(&output);
    assert_eq!(report["data"]["resume"]["resumed"], true);
    assert_migrated_product_rows(&target, 2).await;
}

#[tokio::test]
async fn resume_rejects_changed_source_plan_and_different_source_binding() {
    let (_guard, source) = temp_sqlite_url("migration-plan-source");
    let (_guard2, target) = temp_sqlite_url("migration-plan-target");
    let source_db = seed_database(&source, 2).await;
    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!failed.status.success());
    let (_other_guard, other_source) = temp_sqlite_url("migration-other-source");
    seed_database(&other_source, 2).await.close().await.unwrap();
    let other = run_migration(&other_source, &target, &[]).await;
    assert!(!other.status.success());
    assert!(String::from_utf8_lossy(&other.stderr).contains("must be empty"));
    source_db
        .execute_unprepared_sql("DELETE FROM account_profiles WHERE id=2", None)
        .await
        .unwrap();
    source_db.close().await.unwrap();
    let changed = run_migration(&source, &target, &[]).await;
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stderr).contains("does not match"));
}

#[tokio::test]
async fn preflight_rejects_same_endpoint_missing_tables_and_unknown_history() {
    let (_guard, source) = temp_sqlite_url("migration-invalid-source");
    let (_guard2, target) = temp_sqlite_url("migration-invalid-target");
    let db = seed_database(&source, 1).await;
    let same = run_migration(&source, &source.replace("mode=rwc", "mode=ro"), &[]).await;
    assert!(!same.status.success());
    assert!(String::from_utf8_lossy(&same.stderr).contains("different database endpoints"));
    db.execute_unprepared_sql("DROP TABLE yggdrasil_session_forward_servers", None)
        .await
        .unwrap();
    let missing = run_migration(&source, &target, &[]).await;
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("yggdrasil_session_forward_servers"));
    let (_history_guard, history_source) = temp_sqlite_url("migration-unknown-history");
    let history_db = seed_database(&history_source, 1).await;
    history_db.execute_unprepared_sql("UPDATE seaql_migrations SET version='unknown' WHERE version=(SELECT MIN(version) FROM seaql_migrations)", None).await.unwrap();
    let unknown = run_migration(&history_source, &target, &[]).await;
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("history"));
    history_db.close().await.unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn migration_defaults_sqlite_target_to_create_and_keeps_progress_out_of_json() {
    let (_guard, source) = temp_sqlite_url("migration-no-mode-source");
    let (_guard2, target) = temp_sqlite_url("migration-no-mode-target");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = target.split('?').next().unwrap();
    let output = run_migration(&source, target, &[("ASTER_CLI_PROGRESS", "true")]).await;
    assert_ready_report(&output);
    let progress = String::from_utf8_lossy(&output.stderr);
    for stage in [
        "preflight",
        "structure_prepare",
        "data_copy",
        "verification",
    ] {
        assert!(progress.contains(stage), "{progress}");
    }
    assert!(!String::from_utf8_lossy(&output.stdout).contains("[database-migrate]"));
    assert_migrated_product_rows(target, 1).await;
    let human = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            target,
            "--verify-only",
            "--output-format",
            "human",
        ],
        &[],
    );
    assert!(human.status.success());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("Database verification complete"));
    assert!(text.contains("Cutover:"));
    assert!(!text.contains('\u{1b}'));
}

#[tokio::test]
async fn sqlite_dry_run_is_read_only_and_apply_preserves_complete_product_rows() {
    let (_source_guard, source) = temp_sqlite_url("migration-source");
    let (target_guard, target) = temp_sqlite_url("migration-target");
    let source_db = seed_database(&source, 1).await;
    source_db
        .close()
        .await
        .expect("source should close before migration");

    let target_path = target_guard.path().join("database.db");
    std::fs::write(&target_path, [])
        .expect("empty target file should be created for read-only preview");
    let empty_target_before =
        std::fs::read(&target_path).expect("target should be readable before preview");
    let dry_run = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--dry-run",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        dry_run.status.success(),
        "{}",
        String::from_utf8_lossy(&dry_run.stderr)
    );
    let dry_report: Value =
        serde_json::from_slice(&dry_run.stdout).expect("dry-run should be JSON");
    assert_eq!(dry_report["data"]["mode"], "dry_run");
    assert_eq!(
        std::fs::read(&target_path).expect("target should remain readable"),
        empty_target_before
    );
    assert!(
        std::fs::read_dir(target_guard.path())
            .expect("target directory should list")
            .count()
            == 1
    );
    let human = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--dry-run",
            "--output-format",
            "human",
        ],
        &[],
    );
    assert!(human.status.success());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("not performed (dry-run)"));
    assert!(!text.contains("blocked by verification issues"));

    let apply = run_migration(&source, &target, &[]).await;
    assert!(
        apply.status.success(),
        "{}",
        String::from_utf8_lossy(&apply.stderr)
    );
    let report: Value = serde_json::from_slice(&apply.stdout).expect("apply should be JSON");
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_eq!(report["data"]["resume"]["resumed"], false);
    assert_migrated_product_rows(&target, 1).await;
}

#[tokio::test]
async fn sqlite_resume_continues_after_a_committed_batch_without_duplicates() {
    let (_source_guard, source) = temp_sqlite_url("migration-resume-source");
    let (_target_guard, target) = temp_sqlite_url("migration-resume-target");
    let source_db = seed_database(&source, 2).await;
    source_db
        .close()
        .await
        .expect("source should close before migration");

    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(
        !failed.status.success(),
        "injected failure must fail the first attempt"
    );
    let resumed = run_migration(&source, &target, &[]).await;
    assert!(
        resumed.status.success(),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let report: Value = serde_json::from_slice(&resumed.stdout).expect("resume should be JSON");
    assert_eq!(report["data"]["resume"]["resumed"], true);
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_migrated_product_rows(&target, 2).await;
}

#[tokio::test]
async fn failed_resume_checkpoint_and_error_output_never_store_database_credentials() {
    let (_source_guard, source) = temp_sqlite_url("migration-redaction-source");
    let admin_url = common::database::postgres_test_database_url().await;
    let admin = Database::connect(&admin_url).await.unwrap();
    let role = format!("migration_redaction_{}", uuid::Uuid::new_v4().simple());
    let password = format!("migration-test-{}", uuid::Uuid::new_v4().simple());
    admin
        .execute_unprepared_sql(
            &format!("CREATE ROLE {role} LOGIN PASSWORD '{password}'"),
            None,
        )
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(
            &format!("GRANT USAGE,CREATE ON SCHEMA public TO {role}"),
            None,
        )
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(
            &format!("GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO {role}"),
            None,
        )
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(
            &format!("GRANT ALL ON ALL SEQUENCES IN SCHEMA public TO {role}"),
            None,
        )
        .await
        .unwrap();
    let mut target_url = url::Url::parse(&admin_url).unwrap();
    target_url.set_username(&role).unwrap();
    target_url.set_password(Some(&password)).unwrap();
    let target = target_url.to_string();
    let password = target_url.password().unwrap();
    let source_db = seed_database(&source, 2).await;
    source_db.close().await.expect("source should close");

    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!failed.status.success());
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(!stderr.contains(password));

    let target_db = Database::connect(&target)
        .await
        .expect("partial target should connect for checkpoint audit");
    let row = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT source_database_url, target_database_url, last_error FROM aster_cli_database_migrations",
        ))
        .await
        .expect("checkpoint should query")
        .expect("failed attempt should persist a checkpoint");
    for index in 0..3 {
        let value = row
            .try_get_by_index::<Option<String>>(index)
            .expect("checkpoint values should decode");
        if let Some(value) = value {
            assert!(!value.contains(password));
            assert!(value.contains("***") || !value.contains("@"));
        }
    }
    target_db
        .close()
        .await
        .expect("checkpoint audit connection should close");
    admin
        .execute_unprepared_sql(&format!("DROP OWNED BY {role} CASCADE"), None)
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(&format!("DROP ROLE {role}"), None)
        .await
        .unwrap();
    admin.close().await.unwrap();
}

#[test]
fn apply_without_confirmation_fails_before_opening_any_database() {
    let (_guard, source) = temp_sqlite_url("migration-confirm-source");
    let (_guard, target) = temp_sqlite_url("migration-confirm-target");
    let source_path = sqlite_file_path(&source);
    let target_path = sqlite_file_path(&target);
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(!output.status.success());
    let error: Value =
        serde_json::from_slice(&output.stderr).expect("confirmation error should be JSON");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--yes")
    );
    assert!(!source_path.exists());
    assert!(!target_path.exists());
}

#[cfg(unix)]
#[test]
fn migration_terminal_confirmation_accepts_declines_and_cancels_without_server_bootstrap() {
    let (guard, source) = temp_sqlite_url("migration-terminal");
    let target = format!("sqlite://{}", guard.path().join("target.db").display());
    let args = serde_json::to_string(&[
        "database-migrate",
        "--source-database-url",
        &source,
        "--target-database-url",
        &target,
        "--output-format",
        "json",
    ])
    .unwrap();
    let mut python = Command::new("python3");
    isolate_cli_environment(&mut python);
    let output = python
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/cli_terminal.py"
        ))
        .arg(env!("CARGO_BIN_EXE_aster_yggdrasil"))
        .arg(guard.path())
        .arg("true")
        .arg(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cases: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(cases.len(), 3);
    for case in &cases[..2] {
        assert_eq!(case["exit"], 130);
        assert!(case["stdout"].as_str().unwrap().is_empty());
        assert!(case["terminal"].as_str().unwrap().contains("canceled"));
    }
    assert_eq!(cases[2]["exit"], 1);
    assert!(
        cases[2]["terminal"]
            .as_str()
            .unwrap()
            .contains("does not exist")
    );
    assert_eq!(std::fs::read_dir(guard.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn source_unknown_tables_and_nonempty_targets_are_rejected_before_copy() {
    let (_source_guard, source) = temp_sqlite_url("migration-preflight-source");
    let (_target_guard, target) = temp_sqlite_url("migration-preflight-target");
    let target_path = sqlite_file_path(&target);
    std::fs::write(&target_path, []).expect("empty read-only preview target should exist");
    let source_db = seed_database(&source, 1).await;
    source_db
        .execute_unprepared_sql("CREATE TABLE operator_notes (id INTEGER PRIMARY KEY)", None)
        .await
        .expect("unknown table should create");
    source_db.close().await.expect("source should close");
    let unknown = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--dry-run",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(!unknown.status.success());
    let error: Value =
        serde_json::from_slice(&unknown.stderr).expect("unknown-table error should be JSON");
    let error_message = error["error"]["message"]
        .as_str()
        .or_else(|| error["message"].as_str())
        .expect("unknown-table error message should exist");
    assert!(error_message.contains("operator_notes"), "{error}");
    assert_eq!(
        std::fs::metadata(target_path).unwrap().len(),
        0,
        "preflight cannot mutate the target"
    );

    let (_source_guard, source) = temp_sqlite_url("migration-nonempty-source");
    let (_target_guard, target) = temp_sqlite_url("migration-nonempty-target");
    let source_db = seed_database(&source, 1).await;
    source_db.close().await.expect("source should close");
    let target_db = migrated_database(&target).await;
    target_db
        .execute_unprepared_sql(&account_sql(1, "existing", "2026-11-28T00:00:00Z"), None)
        .await
        .expect("existing target row should insert");
    target_db.close().await.expect("target should close");
    let rejected = run_migration(&source, &target, &[]).await;
    assert!(!rejected.status.success());
    let error: Value =
        serde_json::from_slice(&rejected.stderr).expect("nonempty-target error should be JSON");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("must be empty")
    );
}

async fn cross_backend_e2e(target: String) {
    let (_guard, source) = temp_sqlite_url("migration-cross-backend-source");
    let source_db = seed_database(&source, 1).await;
    source_db
        .close()
        .await
        .expect("source should close before migration");
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = assert_ready_report(&output);
    assert_eq!(report["data"]["ready_to_cutover"], true);
    let url = report["data"]["target"]["database_url"]
        .as_str()
        .expect("redacted target url should be present");
    assert!(
        !url.contains("asterpass"),
        "report must redact database credentials: {url}"
    );
    assert_migrated_product_rows(&target, 1).await;
}

async fn cross_backend_chain(source_backend: &str, target_backend: &str) {
    let source = match source_backend {
        "postgres" => common::database::postgres_test_database_url().await,
        "mysql" => common::database::mysql_test_database_url().await,
        _ => panic!("unsupported source fixture backend"),
    };
    let (_sqlite_guard, sqlite) = temp_sqlite_url("migration-chain-seed");
    let sqlite_db = seed_database(&sqlite, 1).await;
    sqlite_db.close().await.expect("seed should close");
    let first = run_migration(&sqlite, &source, &[]).await;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    if source_backend == "postgres" {
        let db = Database::connect(&source).await.unwrap();
        db.execute_unprepared_sql(
            "ALTER TABLE account_profiles ALTER COLUMN avatar_version TYPE SMALLINT",
            None,
        )
        .await
        .unwrap();
        db.close().await.unwrap();
    }

    let (target_guard, target) = match target_backend {
        "postgres" => (None, common::database::postgres_test_database_url().await),
        "mysql" => (None, common::database::mysql_test_database_url().await),
        "sqlite" => {
            let (guard, url) = temp_sqlite_url("migration-chain-target");
            (Some(guard), url)
        }
        _ => panic!("unsupported target fixture backend"),
    };
    let _target_guard = target_guard;
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = assert_ready_report(&output);
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_migrated_product_rows(&target, 1).await;
}

async fn cross_backend_resume(source_backend: &str, target_backend: &str) {
    let (source_guard, source) = match source_backend {
        "sqlite" => {
            let (guard, url) = temp_sqlite_url("migration-resume-cross-source");
            (Some(guard), url)
        }
        "postgres" => (None, common::database::postgres_test_database_url().await),
        "mysql" => (None, common::database::mysql_test_database_url().await),
        _ => panic!("unsupported source fixture backend"),
    };
    let _source_guard = source_guard;
    if source_backend == "sqlite" {
        let source_db = seed_database(&source, 2).await;
        source_db.close().await.expect("source should close");
    } else {
        let (_seed_guard, seed) = temp_sqlite_url("migration-resume-cross-seed");
        let seed_db = seed_database(&seed, 2).await;
        seed_db.close().await.expect("seed should close");
        let seeded = run_migration(&seed, &source, &[]).await;
        assert!(
            seeded.status.success(),
            "{}",
            String::from_utf8_lossy(&seeded.stderr)
        );
    }

    let (target_guard, target) = match target_backend {
        "postgres" => (None, common::database::postgres_test_database_url().await),
        "mysql" => (None, common::database::mysql_test_database_url().await),
        "sqlite" => {
            let (guard, url) = temp_sqlite_url("migration-resume-cross-target");
            (Some(guard), url)
        }
        _ => panic!("unsupported target fixture backend"),
    };
    let _target_guard = target_guard;
    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!failed.status.success(), "injected batch failure must fail");
    let resumed = run_migration(&source, &target, &[]).await;
    assert!(
        resumed.status.success(),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let report = assert_ready_report(&resumed);
    assert_eq!(report["data"]["resume"]["resumed"], true);
    assert_eq!(report["data"]["resume"]["status"], "completed");
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_migrated_product_rows(&target, 2).await;
}

#[tokio::test]
async fn sqlite_to_postgres_copies_all_product_data_and_redacts_credentials() {
    let target = common::database::empty_postgres_test_database_url().await;
    let db = Database::connect(&target).await.unwrap();
    let row = db.query_one_raw(Statement::from_string(sea_orm::DbBackend::Postgres,
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=current_schema() AND table_name='account_profiles'"
    )).await.unwrap().unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    db.close().await.unwrap();
    cross_backend_e2e(target).await;
}

#[tokio::test]
async fn sqlite_to_postgres_resumes_after_a_committed_batch() {
    cross_backend_resume("sqlite", "postgres").await;
}

#[tokio::test]
async fn sqlite_to_mysql_copies_all_product_data_and_redacts_credentials() {
    cross_backend_e2e(common::database::mysql_test_database_url().await).await;
}

#[tokio::test]
async fn sqlite_to_mysql_resumes_after_a_committed_batch() {
    cross_backend_resume("sqlite", "mysql").await;
}

#[tokio::test]
async fn postgres_to_mysql_copies_all_product_data() {
    cross_backend_chain("postgres", "mysql").await;
}

#[tokio::test]
async fn postgres_to_mysql_resumes_after_a_committed_batch() {
    cross_backend_resume("postgres", "mysql").await;
}

#[tokio::test]
async fn mysql_to_sqlite_copies_all_product_data() {
    cross_backend_chain("mysql", "sqlite").await;
}

#[tokio::test]
async fn mysql_to_sqlite_resumes_after_a_committed_batch() {
    cross_backend_resume("mysql", "sqlite").await;
}

#[tokio::test]
async fn postgres_to_sqlite_copies_all_product_data() {
    cross_backend_chain("postgres", "sqlite").await;
}

#[tokio::test]
async fn postgres_to_sqlite_resumes_after_a_committed_batch() {
    cross_backend_resume("postgres", "sqlite").await;
}

#[tokio::test]
async fn mysql_to_postgres_copies_all_product_data() {
    cross_backend_chain("mysql", "postgres").await;
}

#[tokio::test]
async fn mysql_to_postgres_resumes_after_a_committed_batch() {
    cross_backend_resume("mysql", "postgres").await;
}

#[tokio::test]
async fn sqlite_encoded_paths_empty_query_and_missing_primary_key_preflight() {
    let (source_guard, source) = temp_sqlite_url("migration-encoded-source");
    let (_target_guard, target) = temp_sqlite_url("migration-encoded-target");
    seed_database(&source, 1).await.close().await.unwrap();
    let original = source_guard.path().join("database.db");
    let renamed = source_guard.path().join("source data.db");
    std::fs::rename(original, &renamed).unwrap();
    let source = format!(
        "sqlite://{}?mode=rw",
        url::Url::from_file_path(&renamed).unwrap().path()
    );
    let target = format!("{}?", target.split('?').next().unwrap());
    let report = assert_ready_report(&run_migration(&source, &target, &[]).await);
    assert_eq!(
        report["data"]["verification"]["field_values_compared"],
        false
    );
    let db = Database::connect(&source).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE yggdrasil_session_forward_servers RENAME TO old_session_forward_servers",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql("CREATE TABLE yggdrasil_session_forward_servers AS SELECT * FROM old_session_forward_servers", None)
        .await
        .unwrap();
    db.execute_unprepared_sql("DROP TABLE old_session_forward_servers", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let output = run_migration(&source, &target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no primary key"));
}

#[tokio::test]
async fn completed_checkpoint_cannot_skip_a_new_copy_after_source_changes() {
    let (_source_guard, source) = temp_sqlite_url("migration-report-source");
    let (_target_guard, target) = temp_sqlite_url("migration-report-target");
    let source_db = seed_database(&source, 1).await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    source_db
        .execute_unprepared_sql("UPDATE account_profiles SET display_name='changed'", None)
        .await
        .unwrap();
    let output = run_migration(&source, &target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("checkpoint is completed"));
    let preview = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--dry-run",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(!preview.status.success());
    source_db.close().await.unwrap();
}

#[tokio::test]
async fn sqlite_to_postgres_supports_nonpositive_ids_and_resets_sequence_to_first_positive() {
    let (_source_guard, source) = temp_sqlite_url("migration-zero-id");
    let db = seed_database(&source, 0).await;
    db.execute_unprepared_sql(&account_sql(0, "zero", "2026-11-28T00:00:00Z"), None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let db = Database::connect(&target).await.unwrap();
    let zero = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT id FROM aster_forge_auth_accounts WHERE username='zero'",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(zero.try_get_by_index::<i64>(0).unwrap(), 0);
    let row = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT nextval(pg_get_serial_sequence('aster_forge_auth_accounts','id'))",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 1);
    db.close().await.unwrap();
}

async fn assert_target_apply_exclusion(target: &str) {
    let (_source_guard, source) = temp_sqlite_url("migration-lock-source");
    seed_database(&source, 1).await.close().await.unwrap();
    let db = Database::connect(target).await.unwrap();
    let mut pg = None;
    let mut mysql = None;
    let mut sqlite = None;
    match db.get_database_backend() {
        sea_orm::DbBackend::Postgres => {
            let mut session = db
                .get_postgres_connection_pool()
                .acquire()
                .await
                .unwrap()
                .detach();
            sea_orm::sqlx::query("SELECT pg_advisory_lock(1548690069)")
                .execute(&mut session)
                .await
                .unwrap();
            pg = Some(session);
        }
        sea_orm::DbBackend::MySql => {
            let mut session = db
                .get_mysql_connection_pool()
                .acquire()
                .await
                .unwrap()
                .detach();
            sea_orm::sqlx::query("SELECT GET_LOCK(CONCAT('aster_yggdrasil:copy:', LEFT(SHA2(DATABASE(), 256), 32)), 0)").execute(&mut session).await.unwrap();
            mysql = Some(session);
        }
        sea_orm::DbBackend::Sqlite => {
            let path = sqlite_file_path(target);
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(format!("{}.migration.lock", path.display()))
                .unwrap();
            file.try_lock().unwrap();
            sqlite = Some(file);
        }
        _ => panic!("unexpected fixture backend"),
    }
    let output = run_migration(&source, target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("another database migration"));
    if let Some(session) = &mut pg {
        let released: bool = sea_orm::sqlx::query_scalar("SELECT pg_advisory_unlock(1548690069)")
            .fetch_one(session)
            .await
            .unwrap();
        assert!(released);
    }
    if let Some(session) = &mut mysql {
        let released: Option<i64> = sea_orm::sqlx::query_scalar(
            "SELECT RELEASE_LOCK(CONCAT('aster_yggdrasil:copy:', LEFT(SHA2(DATABASE(), 256), 32)))",
        )
        .fetch_one(session)
        .await
        .unwrap();
        assert_eq!(released, Some(1));
    }
    drop((pg, mysql, sqlite));
    db.close().await.unwrap();
    assert_ready_report(&run_migration(&source, target, &[]).await);
    assert_migrated_product_rows(target, 1).await;
}

#[tokio::test]
async fn sqlite_apply_excludes_another_process_and_releases_lock() {
    let (_guard, target) = temp_sqlite_url("migration-lock-target");
    assert_target_apply_exclusion(&target).await;
}

#[tokio::test]
async fn postgres_apply_excludes_another_process_and_releases_lock() {
    assert_target_apply_exclusion(&common::database::postgres_test_database_url().await).await;
}

#[tokio::test]
async fn mysql_apply_excludes_another_process_and_releases_lock() {
    assert_target_apply_exclusion(&common::database::mysql_test_database_url().await).await;
}

#[tokio::test]
async fn verify_only_rejects_unfinished_finalization_after_last_committed_batch() {
    let (_guard, source) = temp_sqlite_url("migration-finalize-source");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    // The fixture has one batch per table; follow the product table registry
    // rather than a historical count that drifts when new tables are added.
    let last_batch = TABLES.len().to_string();
    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "70000"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", &last_batch),
        ],
    )
    .await;
    assert!(!failed.status.success());
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["data"]["verification"]["count_mismatches"],
        serde_json::json!([])
    );
    assert_eq!(report["data"]["ready_to_cutover"], false);
    assert!(
        report["data"]["stages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|stage| stage["name"] == "resume")
    );
    let human = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "human",
        ],
        &[],
    );
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("finish sequence reset and checkpoint finalization"));
    assert!(!text.contains("blocked by verification issues"));
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    assert_migrated_product_rows(&target, 1).await;
}

#[tokio::test]
async fn mysql_preserves_zero_ids_and_rejects_nontransactional_checkpoints() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-zero");
    let source_db = seed_database(&source, 0).await;
    source_db
        .execute_unprepared_sql(&account_sql(0, "zero", "2026-11-28T00:00:00Z"), None)
        .await
        .unwrap();
    source_db.close().await.unwrap();
    let target = common::database::mysql_test_database_url().await;
    let failed = run_migration(&source, &target, &[("ASTER_CLI_FAIL_AFTER_BATCHES", "1")]).await;
    assert!(!failed.status.success());
    let db = Database::connect(&target).await.unwrap();
    let zero = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT id FROM aster_forge_auth_accounts WHERE username='zero'",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(zero.try_get_by_index::<i64>(0).unwrap(), 0);
    db.execute_unprepared_sql(
        "ALTER TABLE aster_cli_database_migrations ENGINE=MyISAM",
        None,
    )
    .await
    .unwrap();
    let rejected = run_migration(&source, &target, &[]).await;
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("InnoDB"));
    db.execute_unprepared_sql(
        "ALTER TABLE aster_cli_database_migrations ENGINE=InnoDB",
        None,
    )
    .await
    .unwrap();
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_eq!(report["data"]["totals"]["target_rows"], 1);
    let zero = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT id FROM aster_forge_auth_accounts WHERE username='zero'",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(zero.try_get_by_index::<i64>(0).unwrap(), 0);
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_alias_and_dbname_option_cannot_target_the_source_database() {
    let source = common::database::postgres_test_database_url().await;
    migrated_database(&source).await.close().await.unwrap();
    let mut target = url::Url::parse(&source).unwrap();
    target.set_host(Some("localhost")).unwrap();
    let name = target.path().trim_start_matches('/').to_string();
    target.set_path("/");
    target.query_pairs_mut().append_pair("dbname", &name);
    let output = run_migration(&source, target.as_str(), &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("different database endpoints"));
    let db = Database::connect(&source).await.unwrap();
    let row = db.query_one_raw(Statement::from_string(db.get_database_backend(), "SELECT COUNT(*) FROM information_schema.tables WHERE table_name='aster_cli_database_migrations' AND table_schema=current_schema()")).await.unwrap().unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    db.close().await.unwrap();
}

#[tokio::test]
async fn nonempty_target_with_pending_schema_is_rejected_before_schema_mutation() {
    let (_guard, source) = temp_sqlite_url("migration-pre-ddl-source");
    let (_target_guard, target) = temp_sqlite_url("migration-pre-ddl-target");
    seed_database(&source, 1).await.close().await.unwrap();
    let db = seed_database(&target, 1).await;
    // Model pending history without invoking an irreversible schema rollback.
    db.execute_unprepared_sql(
        &format!(
            "DELETE FROM seaql_migrations WHERE version='{}'",
            latest_migration_version()
        ),
        None,
    )
    .await
    .unwrap();
    async fn history(db: &DatabaseConnection) -> Vec<String> {
        db.query_all_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT version FROM seaql_migrations ORDER BY version",
        ))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect()
    }
    let before = history(&db).await;
    let schema = sqlite_schema_snapshot(&db).await;
    let aster_forge_auth_accounts = table_snapshot(&db, "aster_forge_auth_accounts").await;
    let output = run_migration(&source, &target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("must be empty"));
    assert_eq!(history(&db).await, before);
    assert_eq!(sqlite_schema_snapshot(&db).await, schema);
    assert_eq!(
        table_snapshot(&db, "aster_forge_auth_accounts").await,
        aster_forge_auth_accounts
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn sqlite_encoded_open_mode_and_sqlite_like_user_table_are_not_ignored() {
    let (_guard, source) = temp_sqlite_url("migration-sqlite-reserved-like");
    let (target_guard, target) = temp_sqlite_url("migration-explicit-mode");
    let db = seed_database(&source, 1).await;
    let explicit = target.replace("mode=rwc", "%6dode=rw");
    let failed = run_migration(&source, &explicit, &[]).await;
    assert!(!failed.status.success());
    assert!(!target_guard.path().join("database.db").exists());
    db.execute_unprepared_sql("CREATE TABLE sqliteNotes (id INTEGER PRIMARY KEY)", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let output = run_migration(&source, &target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("sqliteNotes"));
}

#[tokio::test]
async fn relative_sqlite_source_cannot_resume_from_another_directory() {
    let (first_guard, first) = temp_sqlite_url("migration-relative-first");
    let (second_guard, second) = temp_sqlite_url("migration-relative-second");
    let (_target_guard, target) = temp_sqlite_url("migration-relative-target");
    seed_database(&first, 2).await.close().await.unwrap();
    seed_database(&second, 2).await.close().await.unwrap();
    let args = [
        "database-migrate",
        "--source-database-url",
        "sqlite://database.db?mode=rw",
        "--target-database-url",
        &target,
        "--yes",
        "--output-format",
        "json",
    ];
    let failed = cli()
        .args(args)
        .current_dir(first_guard.path())
        .env("ASTER_CLI_COPY_BATCH_SIZE", "1")
        .env("ASTER_CLI_FAIL_AFTER_BATCHES", "1")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let rejected = cli()
        .args(args)
        .current_dir(second_guard.path())
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("must be empty"));
    let resumed = cli()
        .args(args)
        .current_dir(first_guard.path())
        .output()
        .unwrap();
    assert_ready_report(&resumed);
    assert_migrated_product_rows(&target, 2).await;
}

#[tokio::test]
async fn mysql_rejects_overlength_values_without_advancing_the_batch() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-truncation");
    let source_db = seed_database(&source, 1).await;
    source_db
        .execute_unprepared_sql(
            &format!(
                "UPDATE auth_session_extras SET user_agent='{}'",
                "x".repeat(513)
            ),
            None,
        )
        .await
        .unwrap();
    let target = common::database::mysql_test_database_url().await;
    let failed = run_migration(&source, &target, &[]).await;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("auth_session_extras"));
    let db = Database::connect(&target).await.unwrap();
    let row = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT COUNT(*) FROM auth_session_extras",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    let row = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT current_table_offset FROM aster_cli_database_migrations",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    // MySQL only warns when truncating excess trailing spaces even in strict
    // mode. The diagnostic guard must roll this case back as well.
    source_db
        .execute_unprepared_sql(
            &format!(
                "UPDATE auth_session_extras SET user_agent='{}  '",
                "x".repeat(511)
            ),
            None,
        )
        .await
        .unwrap();
    let warning = run_migration(&source, &target, &[]).await;
    assert!(!warning.status.success());
    assert!(String::from_utf8_lossy(&warning.stderr).contains("MySQL reported warnings"));
    source_db
        .execute_unprepared_sql(
            &format!(
                "UPDATE auth_session_extras SET user_agent='{}'",
                "x".repeat(512)
            ),
            None,
        )
        .await
        .unwrap();
    source_db.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let row = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT CHAR_LENGTH(user_agent) FROM auth_session_extras LIMIT 1",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 512);
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_nonowner_verification_checks_every_foreign_key() {
    let (_guard, source) = temp_sqlite_url("migration-pg-reader");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    let initial = assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    let role = format!("migration_reader_{}", uuid::Uuid::new_v4().simple());
    db.execute_unprepared_sql(
        &format!("CREATE ROLE {role} LOGIN PASSWORD 'migration-reader-test-only'"),
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(&format!("GRANT USAGE ON SCHEMA public TO {role}"), None)
        .await
        .unwrap();
    db.execute_unprepared_sql(
        &format!("GRANT SELECT ON ALL TABLES IN SCHEMA public TO {role}"),
        None,
    )
    .await
    .unwrap();
    let mut reader = url::Url::parse(&target).unwrap();
    reader.set_username(&role).unwrap();
    reader
        .set_password(Some("migration-reader-test-only"))
        .unwrap();
    let verified = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            reader.as_str(),
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    let report = assert_ready_report(&verified);
    assert_eq!(
        report["data"]["verification"]["checked_foreign_keys"],
        initial["data"]["verification"]["checked_foreign_keys"]
    );
    let (_copy_guard, copy_target) = temp_sqlite_url("migration-pg-select-only-source");
    assert_ready_report(&run_migration(reader.as_str(), &copy_target, &[]).await);
    assert_migrated_product_rows(&copy_target, 1).await;
    db.execute_unprepared_sql(&format!("DROP OWNED BY {role}"), None)
        .await
        .unwrap();
    db.execute_unprepared_sql(&format!("DROP ROLE {role}"), None)
        .await
        .unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn mysql_timestamp_precision_zero_rejects_fractional_values() {
    let (_guard, source) = temp_sqlite_url("migration-precision-source");
    let db = seed_database(&source, 1).await;
    let target = common::database::mysql_test_database_url().await;
    let target_db = migrated_database(&target).await;
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE aster_forge_auth_accounts MODIFY created_at DATETIME(0) NOT NULL",
            None,
        )
        .await
        .unwrap();
    let failed = run_migration(&source, &target, &[]).await;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("timestamp precision"));
    db.execute_unprepared_sql(
        "UPDATE aster_forge_auth_accounts SET created_at='2026-11-28T01:02:03Z'",
        None,
    )
    .await
    .unwrap();
    db.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn verification_rejects_replaced_foreign_key_with_unchanged_count() {
    let (_guard, source) = temp_sqlite_url("migration-fk-identity-source");
    let (_target_guard, target) = temp_sqlite_url("migration-fk-identity-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("PRAGMA foreign_keys=OFF", None)
        .await
        .unwrap();
    let definition: String = db.query_one_raw(Statement::from_string(db.get_database_backend(), "SELECT sql FROM sqlite_master WHERE type='table' AND name='minecraft_profile_textures'")).await.unwrap().unwrap().try_get_by_index(0).unwrap();
    let changed = definition.replace(
        "REFERENCES \"minecraft_textures\"",
        "REFERENCES \"aster_forge_auth_accounts\"",
    );
    assert_ne!(definition, changed);
    db.execute_unprepared_sql("PRAGMA writable_schema=ON", None)
        .await
        .unwrap();
    db.execute_raw(Statement::from_sql_and_values(
        db.get_database_backend(),
        "UPDATE sqlite_master SET sql=? WHERE type='table' AND name='minecraft_profile_textures'",
        [changed.into()],
    ))
    .await
    .unwrap();
    db.execute_unprepared_sql("PRAGMA writable_schema=OFF", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let verification = &report["data"]["verification"];
    assert_eq!(
        verification["checked_foreign_keys"],
        verification["expected_foreign_keys"]
    );
    assert!(
        !verification["missing_foreign_keys"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(report["data"]["ready_to_cutover"], false);
}

#[tokio::test]
async fn verification_reports_a_dropped_username_index_as_a_missing_unique_constraint() {
    let (_guard, source) = temp_sqlite_url("migration-index-only-source");
    let (_target_guard, target) = temp_sqlite_url("migration-index-only-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("DROP INDEX idx_aster_forge_auth_accounts_username", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert_missing_username_unique_index(&output);
}

#[tokio::test]
async fn changed_resume_plan_fails_before_target_schema_updates() {
    let (_guard, source) = temp_sqlite_url("migration-pre-ddl-plan-source");
    let (_target_guard, target) = temp_sqlite_url("migration-pre-ddl-plan-target");
    let source_db = seed_database(&source, 2).await;
    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!failed.status.success());
    let target_db = Database::connect(&target).await.unwrap();
    target_db
        .execute_unprepared_sql(
            &format!(
                "DELETE FROM seaql_migrations WHERE version='{}'",
                latest_migration_version()
            ),
            None,
        )
        .await
        .unwrap();
    let before: i64 = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT COUNT(*) FROM seaql_migrations",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    let schema = sqlite_schema_snapshot(&target_db).await;
    source_db
        .execute_unprepared_sql(
            "ALTER TABLE aster_forge_auth_accounts ADD COLUMN new_source_column TEXT",
            None,
        )
        .await
        .unwrap();
    source_db.close().await.unwrap();
    for mode in ["--dry-run", "--yes"] {
        let output = run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                mode,
                "--output-format",
                "json",
            ],
            &[],
        );
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("does not match"));
        let after: i64 = target_db
            .query_one_raw(Statement::from_string(
                target_db.get_database_backend(),
                "SELECT COUNT(*) FROM seaql_migrations",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        assert_eq!(before, after);
        assert_eq!(sqlite_schema_snapshot(&target_db).await, schema, "{mode}");
    }
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn json_numbers_larger_than_u64_survive_sqlite_to_postgres() {
    let (_guard, source) = temp_sqlite_url("migration-json-precision-source");
    let db = seed_database(&source, 1).await;
    db.execute_unprepared_sql(
        "ALTER TABLE external_auth_providers RENAME COLUMN options TO old_options",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE external_auth_providers ADD COLUMN options JSON",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(
        "UPDATE external_auth_providers SET options='{\"n\":18446744073709551617}'",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE external_auth_providers DROP COLUMN old_options",
        None,
    )
    .await
    .unwrap();
    db.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    let target_db = migrated_database(&target).await;
    target_db.execute_unprepared_sql("ALTER TABLE external_auth_providers ALTER COLUMN options TYPE jsonb USING options::jsonb", None).await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let value: String = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT options->>'n' FROM external_auth_providers",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    assert_eq!(value, "18446744073709551617");
    target_db.execute_unprepared_sql("UPDATE external_auth_providers SET options='{\"$serde_json::private::Number\":\"1.0\"}'::jsonb", None).await.unwrap();
    let (_marker_guard, marker_target) = temp_sqlite_url("migration-json-marker-target");
    assert_ready_report(&run_migration(&target, &marker_target, &[]).await);
    let marker_db = Database::connect(&marker_target).await.unwrap();
    let raw: String = marker_db
        .query_one_raw(Statement::from_string(
            marker_db.get_database_backend(),
            "SELECT options FROM external_auth_providers",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["$serde_json::private::Number"], "1.0");
    marker_db.close().await.unwrap();
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn verification_rejects_missing_ordinary_unique_constraint() {
    let (_guard, source) = temp_sqlite_url("migration-unique-source");
    let (_target_guard, target) = temp_sqlite_url("migration-unique-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("DROP INDEX idx_aster_forge_auth_accounts_username", None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    assert!(
        report["data"]["verification"]["missing_unique_constraints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value.as_str().unwrap().contains("username"))
    );
}

#[tokio::test]
async fn altered_expression_index_and_partial_unique_index_are_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-altered-index-source");
    let (_target_guard, target) = temp_sqlite_url("migration-altered-index-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    let args = [
        "database-migrate",
        "--source-database-url",
        &source,
        "--target-database-url",
        &target,
        "--verify-only",
        "--output-format",
        "json",
    ];
    for suffix in [", id)", ") WHERE deleted_at IS NOT NULL"] {
        db.execute_unprepared_sql("DROP INDEX idx_aster_forge_auth_accounts_username", None)
            .await
            .unwrap();
        db.execute_unprepared_sql(&format!("CREATE UNIQUE INDEX idx_aster_forge_auth_accounts_username ON aster_forge_auth_accounts (username,(CASE WHEN deleted_at IS NULL THEN 1 ELSE NULL END){suffix}"), None).await.unwrap();
        let output = run_cli(&args, &[]);
        assert!(!output.status.success());
        // A required index altered into an expression or partial index no longer matches.
        assert!(String::from_utf8_lossy(&output.stderr).contains("unique index"));
    }
    db.execute_unprepared_sql("DROP INDEX idx_aster_forge_auth_accounts_username", None)
        .await
        .unwrap();
    db.execute_unprepared_sql("CREATE UNIQUE INDEX idx_aster_forge_auth_accounts_username ON aster_forge_auth_accounts (username)", None).await.unwrap();
    db.execute_unprepared_sql("CREATE UNIQUE INDEX fixture_partial_unique ON aster_forge_auth_accounts(username) WHERE deleted_at IS NULL", None).await.unwrap();
    let output = run_cli(&args, &[]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("partial unique indexes are unsupported")
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_partial_unique_index_is_rejected_without_counting_consumed_rows() {
    let (_guard, source) = temp_sqlite_url("migration-partial-pg-source");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("CREATE UNIQUE INDEX fixture_partial_unique ON aster_forge_auth_accounts(username) WHERE deleted_at IS NULL", None).await.unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("partial unique indexes are unsupported")
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_unique_include_columns_do_not_change_key_but_invalid_indexes_do() {
    let (_guard, source) = temp_sqlite_url("migration-pg-index-validity-source");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("DROP INDEX idx_aster_forge_auth_accounts_username", None)
        .await
        .unwrap();
    db.execute_unprepared_sql(
        "CREATE UNIQUE INDEX idx_aster_forge_auth_accounts_username ON aster_forge_auth_accounts(username) INCLUDE(email)", None
    )
    .await
    .unwrap();
    let args = [
        "database-migrate",
        "--source-database-url",
        &source,
        "--target-database-url",
        &target,
        "--verify-only",
        "--output-format",
        "json",
    ];
    assert_ready_report(&run_cli(&args, &[]));
    db.execute_unprepared_sql("UPDATE pg_index SET indisvalid=false WHERE indexrelid='idx_aster_forge_auth_accounts_username'::regclass", None).await.unwrap();
    let output = run_cli(&args, &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    assert!(
        !report["data"]["verification"]["missing_unique_constraints"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_target_refuses_submicrosecond_loss_and_exact_decimal_sources() {
    let (_guard, source) = temp_sqlite_url("migration-pg-nanoseconds-source");
    let source_db = seed_database(&source, 1).await;
    source_db
        .execute_unprepared_sql(
            "UPDATE aster_forge_auth_accounts SET created_at='2026-11-28T01:02:03.123456789Z'",
            None,
        )
        .await
        .unwrap();
    let target = common::database::postgres_test_database_url().await;
    let failed = run_migration(&source, &target, &[]).await;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("timestamp precision"));
    source_db
        .execute_unprepared_sql(
            "UPDATE aster_forge_auth_accounts SET created_at='2026-11-28T01:02:03.123456Z'",
            None,
        )
        .await
        .unwrap();
    source_db.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let target_db = Database::connect(&target).await.unwrap();
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE account_profiles ALTER COLUMN avatar_version TYPE NUMERIC(20,0)",
            None,
        )
        .await
        .unwrap();
    let (_other_guard, other_target) = temp_sqlite_url("migration-decimal-reject-target");
    let failed = run_migration(&target, &other_target, &[]).await;
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("exact-decimal columns are unsupported")
    );
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn superseded_zero_progress_checkpoint_does_not_block_current_verification() {
    let (_source_guard, source) = temp_sqlite_url("migration-old-checkpoint");
    let (_new_guard, new_source) = temp_sqlite_url("migration-new-checkpoint");
    let (_target_guard, target) = temp_sqlite_url("migration-superseded-target");
    for url in [&source, &new_source] {
        seed_database(url, 1).await.close().await.unwrap();
    }
    let failed = run_migration(&source, &target, &[("ASTER_CLI_COPY_BATCH_SIZE", "0")]).await;
    assert!(!failed.status.success());
    assert_ready_report(&run_migration(&new_source, &target, &[]).await);
    assert_ready_report(&run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &new_source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    ));
    // Identical rows must not make a superseded source look resumable.
    for format in ["json", "human"] {
        let output = run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                "--verify-only",
                "--output-format",
                format,
            ],
            &[],
        );
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("superseded"), "{text}");
        assert!(text.contains("fresh empty target"), "{text}");
        assert!(!text.contains("rerun apply"), "{text}");
        if format == "json" {
            let report: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(report["data"]["ready_to_cutover"], false);
            assert_eq!(
                report["data"]["verification"]["count_mismatches"],
                serde_json::json!([])
            );
        }
    }
    // The old attempt remains blocked even with nonconflicting user IDs.
    let source_db = Database::connect(&source).await.unwrap();
    source_db
        .execute_unprepared_sql("PRAGMA foreign_keys=OFF", None)
        .await
        .unwrap();
    source_db.execute_unprepared_sql("UPDATE aster_forge_auth_accounts SET id=99, public_id='00000000009940008000000000000099', username='stale-user', email='stale@example.test'", None).await.unwrap();
    source_db.close().await.unwrap();
    let target_db = Database::connect(&target).await.unwrap();
    let before = table_snapshot(&target_db, "aster_forge_auth_accounts").await;
    let stale_apply = run_migration(&source, &target, &[]).await;
    assert!(!stale_apply.status.success());
    assert!(String::from_utf8_lossy(&stale_apply.stderr).contains("superseded"));
    assert_eq!(
        table_snapshot(&target_db, "aster_forge_auth_accounts").await,
        before
    );
    target_db.close().await.unwrap();
    let old = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    let report: Value = serde_json::from_slice(&old.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
}

#[tokio::test]
async fn mysql_prefix_and_mixed_function_unique_indexes_are_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-index-semantics");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::mysql_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    for (definition, expected) in [
        ("username(8)", "prefix unique indexes are unsupported"),
        (
            "username, (LOWER(email))",
            "custom expression unique indexes are unsupported",
        ),
    ] {
        db.execute_unprepared_sql(
            "DROP INDEX idx_aster_forge_auth_accounts_username ON aster_forge_auth_accounts",
            None,
        )
        .await
        .unwrap();
        db.execute_unprepared_sql(&format!(
            "CREATE UNIQUE INDEX idx_aster_forge_auth_accounts_username ON aster_forge_auth_accounts ({definition})"
        ), None)
        .await
        .unwrap();
        let output = run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                "--verify-only",
                "--output-format",
                "json",
            ],
            &[],
        );
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_custom_expression_unique_index_is_explicitly_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-pg-expression-index");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "CREATE UNIQUE INDEX fixture_expression_unique ON aster_forge_auth_accounts (LOWER(username))", None
    )
    .await
    .unwrap();
    for (source, target) in [(&source, &target), (&target, &source)] {
        let output = run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                source,
                "--target-database-url",
                target,
                "--verify-only",
                "--output-format",
                "json",
            ],
            &[],
        );
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("custom expression unique indexes are unsupported")
        );
    }
    db.close().await.unwrap();
}

#[tokio::test]
async fn sqlite_custom_expression_unique_index_is_explicitly_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-sqlite-expression-index");
    let (_target_guard, target) = temp_sqlite_url("migration-sqlite-expression-index-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let verify = |source: &str, target: &str| {
        run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                source,
                "--target-database-url",
                target,
                "--verify-only",
                "--output-format",
                "json",
            ],
            &[],
        )
    };
    // Control: the same pair verifies before the expression index exists.
    let control = verify(&source, &target);
    assert!(
        control.status.success(),
        "{}",
        String::from_utf8_lossy(&control.stderr)
    );
    let report: Value = serde_json::from_slice(&control.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], true, "{report}");
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "CREATE UNIQUE INDEX fixture_expression_unique ON aster_forge_auth_accounts (LOWER(username))", None
    )
    .await
    .unwrap();
    // SQLite reports an expression key column without a name; verification
    // refuses the index on either side instead of comparing it as columns.
    for (source, target) in [(&source, &target), (&target, &source)] {
        let output = verify(source, target);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["ok"], false, "{error}");
        assert_eq!(error["error"]["code"], "E005", "{error}");
    }
    db.close().await.unwrap();
}

#[tokio::test]
async fn verification_rejects_changed_foreign_key_actions() {
    let (_guard, source) = temp_sqlite_url("migration-fk-action");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE account_profiles DROP CONSTRAINT fk_account_profiles_account",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql("ALTER TABLE account_profiles ADD CONSTRAINT fk_account_profiles_account FOREIGN KEY(id) REFERENCES aster_forge_auth_accounts(id) ON DELETE SET NULL ON UPDATE SET NULL", None).await.unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    assert!(
        !report["data"]["verification"]["missing_foreign_keys"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn mysql_cross_database_foreign_keys_are_explicitly_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-cross-db-fk");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::mysql_test_database_url().await;
    let legacy = common::database::mysql_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    assert_ready_report(&run_migration(&source, &legacy, &[]).await);
    let legacy_name = url::Url::parse(&legacy)
        .unwrap()
        .path()
        .trim_start_matches('/')
        .to_owned();
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE account_profiles DROP FOREIGN KEY fk_account_profiles_account",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(&format!("ALTER TABLE account_profiles ADD CONSTRAINT fk_account_profiles_account FOREIGN KEY(id) REFERENCES `{legacy_name}`.aster_forge_auth_accounts(id) ON DELETE CASCADE ON UPDATE CASCADE"), None).await.unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("cross-database foreign keys are unsupported")
    );
    db.execute_unprepared_sql(
        "ALTER TABLE account_profiles DROP FOREIGN KEY fk_account_profiles_account",
        None,
    )
    .await
    .unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn mysql_json_refuses_numeric_rewrite_and_preserves_exact_integers() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-json-precision");
    let source_db = seed_database(&source, 1).await;
    let target = common::database::mysql_test_database_url().await;
    let target_db = migrated_database(&target).await;
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE external_auth_providers MODIFY COLUMN options JSON NOT NULL",
            None,
        )
        .await
        .unwrap();
    source_db
        .execute_unprepared_sql(
            "UPDATE external_auth_providers SET options='{\"n\":18446744073709551617}'",
            None,
        )
        .await
        .unwrap();
    let failed = run_migration(&source, &target, &[]).await;
    assert!(!failed.status.success());
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(
        error.contains("external_auth_providers.options")
            && error.contains("MySQL JSON conversion would change"),
        "{error}"
    );
    let row = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT COUNT(*) FROM external_auth_providers",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    source_db
        .execute_unprepared_sql(
            "UPDATE external_auth_providers SET options='{\"n\":1,\"n\":2}'",
            None,
        )
        .await
        .unwrap();
    let duplicate = run_migration(&source, &target, &[]).await;
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("duplicate object members"));
    source_db.execute_unprepared_sql("UPDATE external_auth_providers SET options='{\"n\":18446744073709551615,\"ordinary\":42}'", None).await.unwrap();
    source_db.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let row = target_db.query_one_raw(Statement::from_string(target_db.get_database_backend(),
        "SELECT JSON_UNQUOTE(JSON_EXTRACT(options,'$.n')), JSON_UNQUOTE(JSON_EXTRACT(options,'$.ordinary')) FROM external_auth_providers")).await.unwrap().unwrap();
    assert_eq!(
        row.try_get_by_index::<String>(0).unwrap(),
        "18446744073709551615"
    );
    assert_eq!(row.try_get_by_index::<String>(1).unwrap(), "42");
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_password_rotation_keeps_durable_resume_identity() {
    let (_guard, source) = temp_sqlite_url("migration-rotated-credential");
    seed_database(&source, 2).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    let admin = Database::connect(&target).await.unwrap();
    let role = format!("migration_rotate_{}", uuid::Uuid::new_v4().simple());
    let first = format!("first-{}", uuid::Uuid::new_v4().simple());
    let second = format!("second-{}", uuid::Uuid::new_v4().simple());
    admin
        .execute_unprepared_sql(
            &format!("CREATE ROLE {role} LOGIN PASSWORD '{first}'"),
            None,
        )
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(
            &format!("GRANT USAGE,CREATE ON SCHEMA public TO {role}"),
            None,
        )
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(
            &format!("GRANT ALL ON ALL TABLES IN SCHEMA public TO {role}"),
            None,
        )
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(
            &format!("GRANT ALL ON ALL SEQUENCES IN SCHEMA public TO {role}"),
            None,
        )
        .await
        .unwrap();
    let mut url = url::Url::parse(&target).unwrap();
    url.set_username(&role).unwrap();
    url.set_password(Some(&first)).unwrap();
    let failure = run_migration(
        &source,
        url.as_str(),
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!failure.status.success());
    admin
        .execute_unprepared_sql(&format!("ALTER ROLE {role} PASSWORD '{second}'"), None)
        .await
        .unwrap();
    url.set_password(Some(&second)).unwrap();
    let output = run_migration(&source, url.as_str(), &[]).await;
    let report = assert_ready_report(&output);
    assert_eq!(report["data"]["resume"]["resumed"], true);
    assert_migrated_product_rows(&target, 2).await;
    admin
        .execute_unprepared_sql(&format!("DROP OWNED BY {role} CASCADE"), None)
        .await
        .unwrap();
    admin
        .execute_unprepared_sql(&format!("DROP ROLE {role}"), None)
        .await
        .unwrap();
    admin.close().await.unwrap();
}

#[tokio::test]
async fn postgres_unsupported_null_uniqueness_and_match_full_are_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-pg-semantics");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "CREATE UNIQUE INDEX fixture_null_unique ON aster_forge_auth_accounts(pending_email) NULLS NOT DISTINCT", None
    )
    .await
    .unwrap();
    let verify = || {
        run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                "--verify-only",
                "--output-format",
                "json",
            ],
            &[],
        )
    };
    let output = verify();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("NULLS NOT DISTINCT"));
    db.execute_unprepared_sql("DROP INDEX fixture_null_unique", None)
        .await
        .unwrap();
    db.execute_unprepared_sql(
        "CREATE UNIQUE INDEX fixture_parent_pair ON aster_forge_auth_accounts(id,username)",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql("ALTER TABLE aster_forge_auth_accounts ADD CONSTRAINT fixture_match_full FOREIGN KEY(id,username) REFERENCES aster_forge_auth_accounts(id,username) MATCH FULL", None).await.unwrap();
    let output = verify();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("non-SIMPLE"));
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_generated_columns_are_computed_by_the_target() {
    let (_guard, sqlite) = temp_sqlite_url("migration-generated-seed");
    seed_database(&sqlite, 1).await.close().await.unwrap();
    let source = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&sqlite, &source, &[]).await);
    let target = common::database::postgres_test_database_url().await;
    let source_db = Database::connect(&source).await.unwrap();
    let target_db = migrated_database(&target).await;
    for db in [&source_db, &target_db] {
        db.execute_unprepared_sql("ALTER TABLE aster_forge_auth_accounts ADD COLUMN fixture_generated BIGINT GENERATED ALWAYS AS (id*2) STORED", None).await.unwrap();
    }
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let value = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT fixture_generated FROM aster_forge_auth_accounts",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value.try_get_by_index::<i64>(0).unwrap(), 2);
    source_db.close().await.unwrap();
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn mysql_same_named_unique_index_on_another_table_is_not_skipped() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-index-name");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = common::database::mysql_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "CREATE UNIQUE INDEX idx_minecraft_profiles_name_unique ON aster_forge_auth_accounts(password_hash)", None
    )
    .await
    .unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &target,
            "--target-database-url",
            &source,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    assert!(
        report["data"]["verification"]["missing_unique_constraints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|key| key.as_str().unwrap().contains("password_hash"))
    );
    db.close().await.unwrap();
}

#[tokio::test]
async fn sqlite_nullable_declared_primary_key_is_rejected_before_target_writes() {
    let (_guard, source) = temp_sqlite_url("migration-null-primary-key");
    let (_target_guard, target) = temp_sqlite_url("migration-null-primary-target");
    let db = seed_database(&source, 1).await;
    db.execute_unprepared_sql("PRAGMA foreign_keys=OFF", None)
        .await
        .unwrap();
    db.execute_unprepared_sql("DROP TABLE user_operator_scopes", None)
        .await
        .unwrap();
    db.execute_unprepared_sql(
        "CREATE TABLE user_operator_scopes (id TEXT PRIMARY KEY, value TEXT)",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(
        "INSERT INTO user_operator_scopes VALUES (NULL,'a'),(NULL,'b')",
        None,
    )
    .await
    .unwrap();
    db.close().await.unwrap();
    let output = run_migration(&source, &target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("NULL primary key values"));
    let target_db = Database::connect(&target).await.unwrap();
    let row = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn invalid_boolean_values_roll_back_the_batch_on_sqlite_and_mysql_sources() {
    let (_guard, source) = temp_sqlite_url("migration-bool-source");
    let db = seed_database(&source, 1).await;
    let mysql = common::database::mysql_test_database_url().await;
    assert_ready_report(&run_migration(&source, &mysql, &[]).await);
    let mysql_db = Database::connect(&mysql).await.unwrap();
    for (url, db) in [(&source, &db), (&mysql, &mysql_db)] {
        let (_target_guard, target) = temp_sqlite_url("migration-bool-target");
        let invalid_values = if db.get_database_backend() == sea_orm::DbBackend::Sqlite {
            vec!["-1", "2", "127", "1.5"]
        } else {
            vec!["-1", "2", "127"]
        };
        for invalid in invalid_values {
            db.execute_unprepared_sql(
                &format!("UPDATE aster_forge_auth_accounts SET must_change_password={invalid}"),
                None,
            )
            .await
            .unwrap();
            let output = run_migration(url, &target, &[]).await;
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("boolean must be 0, 1, or NULL"),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let target_db = Database::connect(&target).await.unwrap();
            let count: i64 = target_db
                .query_one_raw(Statement::from_string(
                    target_db.get_database_backend(),
                    "SELECT COUNT(*) FROM aster_forge_auth_accounts",
                ))
                .await
                .unwrap()
                .unwrap()
                .try_get_by_index(0)
                .unwrap();
            assert_eq!(count, 0);
            target_db.close().await.unwrap();
        }
        db.execute_unprepared_sql(
            "UPDATE aster_forge_auth_accounts SET must_change_password=1",
            None,
        )
        .await
        .unwrap();
        assert_ready_report(&run_migration(url, &target, &[]).await);
        let target_db = Database::connect(&target).await.unwrap();
        let value: i64 = target_db
            .query_one_raw(Statement::from_string(
                target_db.get_database_backend(),
                "SELECT must_change_password FROM aster_forge_auth_accounts",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        assert_eq!(value, 1);
        target_db.close().await.unwrap();
    }
    mysql_db.close().await.unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn sqlite_nested_file_uri_is_rejected_before_opening_either_endpoint() {
    let (source_guard, source) = temp_sqlite_url("migration-uri-source");
    let db = seed_database(&source, 1).await;
    let before = table_snapshot(&db, "aster_forge_auth_accounts").await;
    for uri in [
        "sqlite:file:database.db?mode=rw",
        "sqlite:%66ile:database.db?mode=rw",
    ] {
        // A decoy with the literal filename must not redirect the file check.
        #[cfg(not(windows))]
        std::fs::write(source_guard.path().join("file:database.db"), []).unwrap();
        let output = cli()
            .args([
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                uri,
                "--yes",
                "--output-format",
                "json",
            ])
            .current_dir(source_guard.path())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("file: URI paths are unsupported")
        );
        assert_eq!(
            table_snapshot(&db, "aster_forge_auth_accounts").await,
            before
        );
        let tables: i64 = db
            .query_one_raw(Statement::from_string(
                db.get_database_backend(),
                "SELECT COUNT(*) FROM sqlite_master WHERE name='aster_cli_database_migrations'",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        assert_eq!(tables, 0);
    }
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_resume_binds_role_selected_schema_and_allows_password_rotation() {
    let (_guard, fixture) = temp_sqlite_url("migration-schema-fixture");
    seed_database(&fixture, 2).await.close().await.unwrap();
    let source = common::database::postgres_test_database_url().await;
    let db = Database::connect(&source).await.unwrap();
    let roles = [
        format!("migration_a_{}", uuid::Uuid::new_v4().simple()),
        format!("migration_b_{}", uuid::Uuid::new_v4().simple()),
    ];
    let mut urls = Vec::new();
    for role in &roles {
        db.execute_unprepared_sql(
            &format!("CREATE ROLE {role} LOGIN PASSWORD 'schema-test-only'"),
            None,
        )
        .await
        .unwrap();
        db.execute_unprepared_sql(&format!("CREATE SCHEMA {role} AUTHORIZATION {role}"), None)
            .await
            .unwrap();
        let mut url = url::Url::parse(&source).unwrap();
        url.set_username(role).unwrap();
        url.set_password(Some("schema-test-only")).unwrap();
        assert_ready_report(&run_migration(&fixture, url.as_str(), &[]).await);
        urls.push(url);
    }
    let (_target_guard, target) = temp_sqlite_url("migration-schema-target");
    let output = run_migration(
        urls[0].as_str(),
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!output.status.success());
    let output = run_migration(urls[1].as_str(), &target, &[]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("must be empty"));
    db.execute_unprepared_sql(
        &format!(
            "ALTER ROLE {} PASSWORD 'schema-rotated-test-only'",
            roles[0]
        ),
        None,
    )
    .await
    .unwrap();
    urls[0]
        .set_password(Some("schema-rotated-test-only"))
        .unwrap();
    let report = assert_ready_report(&run_migration(urls[0].as_str(), &target, &[]).await);
    assert_eq!(report["data"]["resume"]["resumed"], true);
    assert_migrated_product_rows(&target, 2).await;
    for role in roles {
        db.execute_unprepared_sql(&format!("DROP SCHEMA {role} CASCADE"), None)
            .await
            .unwrap();
        db.execute_unprepared_sql(&format!("DROP OWNED BY {role}"), None)
            .await
            .unwrap();
        db.execute_unprepared_sql(&format!("DROP ROLE {role}"), None)
            .await
            .unwrap();
    }
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_row_security_cannot_hide_target_rows_from_verification() {
    let (_guard, source) = temp_sqlite_url("migration-rls-source");
    let source_db = seed_database(&source, 2).await;
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    source_db
        .execute_unprepared_sql("DELETE FROM account_profiles WHERE id=2", None)
        .await
        .unwrap();
    source_db.close().await.unwrap();
    let db = Database::connect(&target).await.unwrap();
    let role = format!("migration_rls_{}", uuid::Uuid::new_v4().simple());
    for sql in [
        format!("CREATE ROLE {role} LOGIN PASSWORD 'rls-test-only'"),
        format!("GRANT USAGE ON SCHEMA public TO {role}"),
        format!("GRANT SELECT ON ALL TABLES IN SCHEMA public TO {role}"),
        "ALTER TABLE aster_forge_auth_accounts ENABLE ROW LEVEL SECURITY".into(),
        format!(
            "CREATE POLICY migration_visible_user ON aster_forge_auth_accounts TO {role} USING (id=1)"
        ),
    ] {
        db.execute_unprepared_sql(&sql, None).await.unwrap();
    }
    let mut reader = url::Url::parse(&target).unwrap();
    reader.set_username(&role).unwrap();
    reader.set_password(Some("rls-test-only")).unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            reader.as_str(),
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["ok"], false);
    let (_copy_guard, copy_target) = temp_sqlite_url("migration-rls-copy");
    assert!(
        !run_migration(reader.as_str(), &copy_target, &[])
            .await
            .status
            .success()
    );
    db.execute_unprepared_sql(
        "DROP POLICY migration_visible_user ON aster_forge_auth_accounts",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(&format!("DROP OWNED BY {role}"), None)
        .await
        .unwrap();
    db.execute_unprepared_sql(&format!("DROP ROLE {role}"), None)
        .await
        .unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_verification_cannot_reuse_one_foreign_key_for_two_source_keys() {
    let (_guard, fixture) = temp_sqlite_url("migration-fk-multiset-fixture");
    seed_database(&fixture, 1).await.close().await.unwrap();
    let source = common::database::postgres_test_database_url().await;
    let target = common::database::postgres_test_database_url().await;
    for url in [&source, &target] {
        assert_ready_report(&run_migration(&fixture, url, &[]).await);
    }
    let source_db = Database::connect(&source).await.unwrap();
    let target_db = Database::connect(&target).await.unwrap();
    source_db
        .execute_unprepared_sql(
            "ALTER TABLE account_profiles ADD CONSTRAINT fixture_duplicate_fk FOREIGN KEY(id) REFERENCES aster_forge_auth_accounts(id) ON DELETE CASCADE", None
        )
        .await
        .unwrap();
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE account_profiles ADD CONSTRAINT fixture_other_fk FOREIGN KEY(id) REFERENCES aster_forge_auth_accounts(id) ON DELETE RESTRICT", None
        )
        .await
        .unwrap();
    let output = run_cli(
        &[
            "database-migrate",
            "--source-database-url",
            &source,
            "--target-database-url",
            &target,
            "--verify-only",
            "--output-format",
            "json",
        ],
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    let verification = &report["data"]["verification"];
    assert_eq!(
        verification["expected_foreign_keys"],
        verification["checked_foreign_keys"]
    );
    assert_eq!(
        verification["missing_foreign_keys"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        verification["foreign_key_violations"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    source_db.close().await.unwrap();
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn sqlite_ambiguous_and_memory_targets_fail_without_writing_to_source_or_target() {
    let (guard, source) = temp_sqlite_url("migration-persistent-target");
    let db = seed_database(&source, 1).await;
    let rows_before = table_snapshot(&db, "aster_forge_auth_accounts").await;
    for target in [
        "sqlite://sqlite:database.db?mode=rw",
        "sqlite://sqlite://database.db?mode=rw",
        "sqlite://%73qlite:database.db?mode=rw",
        "sqlite::memory:",
        "sqlite://volatile.db?mode=memory",
        "sqlite://volatile.db?%6dode=memory",
        "sqlite://volatile.db?mode=memory&mode=rwc",
    ] {
        let output = cli()
            .args([
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                target,
                "--yes",
                "--output-format",
                "json",
            ])
            .current_dir(guard.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{target}");
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["ok"], false);
        assert!(
            error["error"]["message"].as_str().unwrap().contains(
                if target.contains("sqlite:database")
                    || target.contains("sqlite://database")
                    || target.contains("%73qlite:")
                {
                    "nested SQLite URL"
                } else {
                    "persistent SQLite database"
                }
            ),
            "{error}"
        );
        assert_eq!(
            table_snapshot(&db, "aster_forge_auth_accounts").await,
            rows_before
        );
        assert!(!guard.path().join("volatile.db").exists());
        let tables: i64 = db
            .query_one_raw(Statement::from_string(
                db.get_database_backend(),
                "SELECT COUNT(*) FROM sqlite_master WHERE name='aster_cli_database_migrations'",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        assert_eq!(tables, 0);
    }
    db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_nan_cannot_silently_become_sqlite_null() {
    let (_fixture_guard, fixture) = temp_sqlite_url("migration-nan-fixture");
    seed_database(&fixture, 1).await.close().await.unwrap();
    let source = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&fixture, &source, &[]).await);
    let db = Database::connect(&source).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE account_profiles ADD COLUMN fixture_value DOUBLE PRECISION",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql(
        "UPDATE account_profiles SET fixture_value='NaN'::float8",
        None,
    )
    .await
    .unwrap();
    let (_target_guard, target) = temp_sqlite_url("migration-nan-target");
    let target_db = migrated_database(&target).await;
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE account_profiles ADD COLUMN fixture_value REAL",
            None,
        )
        .await
        .unwrap();
    let output = run_migration(&source, &target, &[]).await;
    assert!(!output.status.success());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    let message = error["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("account_profiles.fixture_value"),
        "{message}"
    );
    assert!(message.contains("NaN cannot be preserved"), "{message}");
    assert!(
        table_snapshot(&target_db, "account_profiles")
            .await
            .is_empty()
    );
    let offset: i64 = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT current_table_offset FROM aster_cli_database_migrations",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    assert_eq!(offset, 0);
    db.execute_unprepared_sql(
        "UPDATE account_profiles SET fixture_value='Infinity'::float8",
        None,
    )
    .await
    .unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let value: f64 = target_db
        .query_one_raw(Statement::from_string(
            target_db.get_database_backend(),
            "SELECT fixture_value FROM account_profiles",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    assert_eq!(value, f64::INFINITY);
    target_db.close().await.unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn target_connection_error_redacts_credentials_after_source_preflight_succeeds() {
    let (_guard, source) = temp_sqlite_url("migration-target-error");
    seed_database(&source, 1).await.close().await.unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let reject_connection = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match listener.accept() {
                Ok((connection, _)) => {
                    drop(connection);
                    return true;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() >= deadline {
                        return false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => panic!("fixture listener failed: {error}"),
            }
        }
    });
    let target = format!("mysql://private-user:target-password-canary@{address}/target");
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        reject_connection.join().unwrap(),
        "CLI must reach the target"
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("failed to connect to database")
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("target-password-canary"));
    assert!(!stderr.contains("private-user"));
}

#[tokio::test]
async fn verify_only_blocks_missing_required_columns_in_json_and_human_reports() {
    let (_guard, source) = temp_sqlite_url("migration-required-source");
    let (_target_guard, target) = temp_sqlite_url("migration-required-target");
    seed_database(&source, 1).await.close().await.unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE aster_forge_auth_accounts DROP COLUMN password_hash",
        None,
    )
    .await
    .unwrap();
    db.close().await.unwrap();
    for format in ["json", "human"] {
        let output = run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                "--verify-only",
                "--output-format",
                format,
            ],
            &[],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if format == "json" {
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["data"]["ready_to_cutover"], false);
            assert_eq!(report["data"]["verification"]["checked"], true);
            assert_eq!(
                report["data"]["verification"]["constraint_checks_performed"],
                false
            );
            assert_eq!(
                report["data"]["verification"]["missing_columns"],
                serde_json::json!(["aster_forge_auth_accounts.password_hash"])
            );
        } else {
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(
                text.contains("missing required column: aster_forge_auth_accounts.password_hash"),
                "{text}"
            );
            assert!(text.contains("0 count mismatch(es)"), "{text}");
            assert!(text.contains("unique constraints not checked"), "{text}");
            assert!(text.contains("foreign keys not checked"), "{text}");
            for misleading in [
                "0 unique conflict(s)",
                "0 foreign-key violation(s)",
                "foreign keys checked=0/0",
                "unique_conflicts=0",
                "foreign_key_violations=0",
                "foreign_keys_checked=0/0",
            ] {
                assert!(!text.contains(misleading), "{text}");
            }
        }
    }
}

#[tokio::test]
async fn postgres_jsonb_refuses_nested_duplicate_members_but_json_preserves_them() {
    let (_guard, source) = temp_sqlite_url("migration-jsonb-duplicates");
    let source_db = seed_database(&source, 1).await;
    source_db
        .execute_unprepared_sql(
            "UPDATE external_auth_providers SET options='{\"nested\":[{\"n\":1,\"n\":2}]}'",
            None,
        )
        .await
        .unwrap();
    let target = common::database::postgres_test_database_url().await;
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE external_auth_providers ALTER COLUMN options TYPE jsonb USING options::jsonb",
        None,
    )
    .await
    .unwrap();
    let failed = run_migration(&source, &target, &[]).await;
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("duplicate object members"));
    let count = db
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT COUNT(*) FROM external_auth_providers",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(count.try_get_by_index::<i64>(0).unwrap(), 0);
    db.execute_unprepared_sql(
        "ALTER TABLE external_auth_providers ALTER COLUMN options TYPE json USING options::json",
        None,
    )
    .await
    .unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let row = db
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT options::text FROM external_auth_providers",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.try_get_by_index::<String>(0).unwrap(),
        "{\"nested\":[{\"n\":1,\"n\":2}]}"
    );
    source_db.close().await.unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn mysql_unsigned_boolean_rejects_non_boolean_values_and_preserves_null_zero_one() {
    let (_guard, seed) = temp_sqlite_url("migration-unsigned-bool-seed");
    seed_database(&seed, 3).await.close().await.unwrap();
    let source = common::database::mysql_test_database_url().await;
    assert_ready_report(&run_migration(&seed, &source, &[]).await);
    let db = Database::connect(&source).await.unwrap();
    db.execute_unprepared_sql(
        "ALTER TABLE aster_forge_auth_accounts MODIFY COLUMN must_change_password TINYINT(1) UNSIGNED NULL", None
    )
    .await
    .unwrap();
    let (_target_guard, target) = temp_sqlite_url("migration-unsigned-bool-target");
    for invalid in ["2", "255"] {
        db.execute_unprepared_sql(
            &format!("UPDATE aster_forge_auth_accounts SET must_change_password={invalid}"),
            None,
        )
        .await
        .unwrap();
        let failed = run_migration(&source, &target, &[]).await;
        assert!(!failed.status.success());
        assert!(String::from_utf8_lossy(&failed.stderr).contains("boolean must be 0, 1, or NULL"));
    }
    db.execute_unprepared_sql(
        "UPDATE aster_forge_auth_accounts SET must_change_password=CASE id WHEN 1 THEN NULL WHEN 2 THEN 0 ELSE 1 END", None
    )
    .await
    .unwrap();
    let target_db = Database::connect(&target).await.unwrap();
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE aster_forge_auth_accounts RENAME COLUMN must_change_password TO old_bool",
            None,
        )
        .await
        .unwrap();
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE aster_forge_auth_accounts ADD COLUMN must_change_password BOOLEAN NULL",
            None,
        )
        .await
        .unwrap();
    target_db
        .execute_unprepared_sql(
            "ALTER TABLE aster_forge_auth_accounts DROP COLUMN old_bool",
            None,
        )
        .await
        .unwrap();
    assert_ready_report(&run_migration(&source, &target, &[]).await);
    let rows = target_db
        .query_all_raw(Statement::from_string(
            sea_orm::DbBackend::Sqlite,
            "SELECT must_change_password FROM aster_forge_auth_accounts ORDER BY id",
        ))
        .await
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row.try_get_by_index::<Option<i64>>(0).unwrap())
            .collect::<Vec<_>>(),
        vec![None, Some(0), Some(1)]
    );
    db.close().await.unwrap();
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn postgres_foreign_key_delete_column_sets_must_match() {
    let (_guard, seed) = temp_sqlite_url("migration-fk-delete-columns");
    seed_database(&seed, 1).await.close().await.unwrap();
    let source = common::database::postgres_test_database_url().await;
    let target = common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&seed, &source, &[]).await);
    assert_ready_report(&run_migration(&seed, &target, &[]).await);
    let source_db = Database::connect(&source).await.unwrap();
    let target_db = Database::connect(&target).await.unwrap();
    for db in [&source_db, &target_db] {
        for sql in [
            "ALTER TABLE aster_forge_auth_accounts ADD CONSTRAINT fixture_parent_pair UNIQUE(id,session_version)",
            "ALTER TABLE account_profiles ADD COLUMN fixture_child_version BIGINT DEFAULT 1",
            "ALTER TABLE account_profiles DROP CONSTRAINT fk_account_profiles_account",
        ] {
            db.execute_unprepared_sql(sql, None).await.unwrap();
        }
    }
    for (source_action, target_action, ready) in [
        ("SET NULL", "SET NULL(id)", false),
        ("SET NULL", "SET NULL(fixture_child_version,id)", true),
        ("SET NULL(id)", "SET NULL(fixture_child_version)", false),
        ("SET NULL(id)", "SET NULL(id)", true),
    ] {
        for (db, action) in [(&source_db, source_action), (&target_db, target_action)] {
            db.execute_unprepared_sql(&format!("ALTER TABLE account_profiles ADD CONSTRAINT fk_account_profiles_account FOREIGN KEY(id,fixture_child_version) REFERENCES aster_forge_auth_accounts(id,session_version) ON DELETE {action}"), None).await.unwrap();
        }
        let output = run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                "--verify-only",
                "--output-format",
                "json",
            ],
            &[],
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            report["data"]["ready_to_cutover"], ready,
            "source={source_action} target={target_action}: {report}"
        );
        assert_eq!(
            report["data"]["verification"]["missing_foreign_keys"]
                .as_array()
                .unwrap()
                .is_empty(),
            ready,
            "{report}"
        );
        for db in [&source_db, &target_db] {
            db.execute_unprepared_sql(
                "ALTER TABLE account_profiles DROP CONSTRAINT fk_account_profiles_account",
                None,
            )
            .await
            .unwrap();
        }
    }
    source_db.close().await.unwrap();
    target_db.close().await.unwrap();
}

#[tokio::test]
async fn mysql_same_backend_verification_detects_changed_unique_key_collation() {
    let (_guard, seed) = temp_sqlite_url("migration-mysql-collation");
    seed_database(&seed, 1).await.close().await.unwrap();
    let source = common::database::mysql_test_database_url().await;
    let target = common::database::mysql_test_database_url().await;
    for url in [&source, &target] {
        assert_ready_report(&run_migration(&seed, url, &[]).await);
    }
    let verify = || {
        run_cli(
            &[
                "database-migrate",
                "--source-database-url",
                &source,
                "--target-database-url",
                &target,
                "--verify-only",
                "--output-format",
                "json",
            ],
            &[],
        )
    };
    assert_ready_report(&verify());
    let db = Database::connect(&target).await.unwrap();
    db.execute_unprepared_sql("ALTER TABLE aster_forge_auth_accounts MODIFY COLUMN username VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_as_cs NOT NULL", None).await.unwrap();
    let output = verify();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["ready_to_cutover"], false);
    assert!(
        report["data"]["verification"]["missing_unique_constraints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|key| key.as_str().unwrap().contains("username"))
    );
    db.close().await.unwrap();
}
