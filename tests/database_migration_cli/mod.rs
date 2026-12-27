//! Shared harness for the end-to-end database migration tests against the shipped CLI
//! binary: spawning it with an isolated environment, seeding fixture databases and
//! asserting on the migration reports and the persisted rows.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

pub(crate) mod apply_and_resume;
pub(crate) mod cross_backend;
pub(crate) mod preflight_and_endpoints;
pub(crate) mod value_fidelity;
pub(crate) mod verify_foreign_keys;
pub(crate) mod verify_indexes;

use aster_forge_db::ExecuteSql as _;
use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, FromQueryResult, Statement};
use serde_json::Value;
use std::process::{Command, Output, Stdio};

pub(crate) const TABLES: &[&str] = &[
    "aster_forge_system_config",
    "aster_forge_system_config_lock",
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
    "user_groups",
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

pub(crate) async fn assert_all_table_values(db: &DatabaseConnection, expected_users: usize) {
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

pub(crate) async fn table_snapshot(db: &DatabaseConnection, table: &str) -> Vec<Value> {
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
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            None
        }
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

pub(crate) fn cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aster_yggdrasil"));
    isolate_cli_environment(&mut command);
    command
}

pub(crate) fn isolate_cli_environment(command: &mut Command) {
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
        .env("ASTER_CLI_MASTER_KEY", crate::common::TEST_MASTER_KEY);
}

pub(crate) fn run_cli(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = cli();
    command.args(args).stdin(Stdio::null());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("migration CLI should spawn")
}

pub(crate) fn temp_sqlite_url(label: &str) -> (aster_forge_utils::raii::TempDirGuard, String) {
    let root =
        std::env::temp_dir().join(format!("asteryggdrasil-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("migration fixture directory should create");
    let guard = aster_forge_utils::raii::TempDirGuard::new(root.clone(), "database migration E2E");
    let path = root.join("database.db");
    let encoded = url::Url::from_file_path(&path).unwrap();
    let url = format!("sqlite://{}?mode=rwc", encoded.path());
    (guard, url)
}

pub(crate) fn sqlite_file_path(url: &str) -> std::path::PathBuf {
    let raw = url
        .strip_prefix("sqlite://")
        .unwrap()
        .split('?')
        .next()
        .unwrap();
    std::path::PathBuf::from(urlencoding::decode(raw).unwrap().as_ref())
}

pub(crate) async fn migrated_database(url: &str) -> DatabaseConnection {
    let db = Database::connect(url)
        .await
        .expect("migration fixture database should connect");
    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &crate::common::secret_keys(),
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

pub(crate) async fn seed_database(url: &str, user_count: usize) -> DatabaseConnection {
    let db = migrated_database(url).await;
    let now = "2026-11-28T09:02:03.123456+08:00";
    let group_key = |name: &str| {
        let key = hex::encode(
            aster_yggdrasil::db::repository::user_group_repo::name_key(name).as_bytes(),
        );
        if db.get_database_backend() == sea_orm::DbBackend::Postgres {
            format!("decode('{key}', 'hex')")
        } else {
            format!("X'{key}'")
        }
    };
    db.execute_unprepared_sql(&format!(
        "INSERT INTO user_groups (id, name, name_key, max_profiles, max_textures, is_default, created_at, updated_at) VALUES (1, '默认用户组', {}, 0, 0, TRUE, '{now}', '{now}'), (2, 'VIP', {}, 2, 3, FALSE, '{now}', '{now}')",
        group_key("默认用户组"),
        group_key("VIP")
    ), None)
    .await
    .expect("fixture user groups should insert");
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
        db.execute_unprepared_sql(
            "UPDATE account_profiles SET user_group_id = 2 WHERE id = 1",
            None,
        )
        .await
        .expect("fixture group membership should update");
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
            "INSERT INTO minecraft_textures (id, user_id, blob_id, texture_type, width, height, texture_model, created_at, updated_at) VALUES (11, 1, 1, 'skin', 64, 64, 'default', '{now}', '{now}')"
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
        for statement in include_str!("../fixtures/database_migration.sql")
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

pub(crate) async fn assert_migrated_product_rows(url: &str, expected_users: usize) {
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

pub(crate) async fn run_migration(
    source: &str,
    target: &str,
    extra_env: &[(&str, &str)],
) -> Output {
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

pub(crate) fn assert_ready_report(output: &Output) -> Value {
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
