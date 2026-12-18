//! Verification of foreign keys: replaced definitions, changed actions, cross-database
//! references, row security and delete column sets.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{
    assert_migrated_product_rows, assert_ready_report, run_cli, run_migration, seed_database,
    temp_sqlite_url,
};

use aster_forge_db::ExecuteSql as _;
use sea_orm::{ConnectionTrait, Database, Statement};
use serde_json::Value;

#[tokio::test]
async fn postgres_nonowner_verification_checks_every_foreign_key() {
    let (_guard, source) = temp_sqlite_url("migration-pg-reader");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn verification_rejects_changed_foreign_key_actions() {
    let (_guard, source) = temp_sqlite_url("migration-fk-action");
    seed_database(&source, 1).await.close().await.unwrap();
    let target = crate::common::database::postgres_test_database_url().await;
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
    let target = crate::common::database::mysql_test_database_url().await;
    let legacy = crate::common::database::mysql_test_database_url().await;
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
async fn postgres_row_security_cannot_hide_target_rows_from_verification() {
    let (_guard, source) = temp_sqlite_url("migration-rls-source");
    let source_db = seed_database(&source, 2).await;
    let target = crate::common::database::postgres_test_database_url().await;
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
    let source = crate::common::database::postgres_test_database_url().await;
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn postgres_foreign_key_delete_column_sets_must_match() {
    let (_guard, seed) = temp_sqlite_url("migration-fk-delete-columns");
    seed_database(&seed, 1).await.close().await.unwrap();
    let source = crate::common::database::postgres_test_database_url().await;
    let target = crate::common::database::postgres_test_database_url().await;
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
