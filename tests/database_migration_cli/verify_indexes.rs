//! Verification of unique indexes: dropped, altered, partial, expression, prefix,
//! include-column, NULLS NOT DISTINCT and collation semantics.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{
    assert_missing_username_unique_index, assert_ready_report, run_cli, run_migration,
    seed_database, temp_sqlite_url,
};

use aster_forge_db::ExecuteSql as _;
use sea_orm::Database;
use serde_json::Value;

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
    let target = crate::common::database::postgres_test_database_url().await;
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
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn mysql_prefix_and_mixed_function_unique_indexes_are_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-index-semantics");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = crate::common::database::mysql_test_database_url().await;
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
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn postgres_unsupported_null_uniqueness_and_match_full_are_rejected() {
    let (_guard, source) = temp_sqlite_url("migration-pg-semantics");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn mysql_same_named_unique_index_on_another_table_is_not_skipped() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-index-name");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = crate::common::database::mysql_test_database_url().await;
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
async fn mysql_same_backend_verification_detects_changed_unique_key_collation() {
    let (_guard, seed) = temp_sqlite_url("migration-mysql-collation");
    seed_database(&seed, 1).await.close().await.unwrap();
    let source = crate::common::database::mysql_test_database_url().await;
    let target = crate::common::database::mysql_test_database_url().await;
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
