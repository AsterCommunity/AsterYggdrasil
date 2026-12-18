//! Dry runs, applies, confirmation, apply locks, durable checkpoints and resume.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{
    TABLES, assert_migrated_product_rows, assert_missing_username_unique_index,
    assert_ready_report, isolate_cli_environment, latest_migration_version, migrated_database,
    run_cli, run_migration, seed_database, sqlite_file_path, sqlite_schema_snapshot,
    table_snapshot, temp_sqlite_url,
};

use aster_forge_db::ExecuteSql as _;
use sea_orm::{ConnectionTrait, Database, Statement};
use serde_json::Value;
use std::process::Command;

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
    assert_target_apply_exclusion(&crate::common::database::postgres_test_database_url().await)
        .await;
}

#[tokio::test]
async fn mysql_apply_excludes_another_process_and_releases_lock() {
    assert_target_apply_exclusion(&crate::common::database::mysql_test_database_url().await).await;
}

#[tokio::test]
async fn verify_only_rejects_unfinished_finalization_after_last_committed_batch() {
    let (_guard, source) = temp_sqlite_url("migration-finalize-source");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn postgres_password_rotation_keeps_durable_resume_identity() {
    let (_guard, source) = temp_sqlite_url("migration-rotated-credential");
    seed_database(&source, 2).await.close().await.unwrap();
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn postgres_resume_binds_role_selected_schema_and_allows_password_rotation() {
    let (_guard, fixture) = temp_sqlite_url("migration-schema-fixture");
    seed_database(&fixture, 2).await.close().await.unwrap();
    let source = crate::common::database::postgres_test_database_url().await;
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
