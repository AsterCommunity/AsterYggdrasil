//! Endpoint parsing (SQLite paths, URIs, memory targets), preflight rejections and
//! credential redaction.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{
    account_sql, assert_migrated_product_rows, assert_ready_report, cli, latest_migration_version,
    migrated_database, run_cli, run_migration, seed_database, sqlite_file_path,
    sqlite_schema_snapshot, table_snapshot, temp_sqlite_url,
};

use aster_forge_db::ExecuteSql as _;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, Statement};
use serde_json::Value;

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
async fn failed_resume_checkpoint_and_error_output_never_store_database_credentials() {
    let (_source_guard, source) = temp_sqlite_url("migration-redaction-source");
    let admin_url = crate::common::database::postgres_test_database_url().await;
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
async fn postgres_alias_and_dbname_option_cannot_target_the_source_database() {
    let source = crate::common::database::postgres_test_database_url().await;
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
