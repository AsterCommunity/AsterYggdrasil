//! Value fidelity across backends: JSON precision, booleans, timestamps, decimals, NaN,
//! zero and negative ids, generated columns and over-length values.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{
    account_sql, assert_ready_report, migrated_database, run_migration, seed_database,
    table_snapshot, temp_sqlite_url,
};

use aster_forge_db::ExecuteSql as _;
use sea_orm::{ConnectionTrait, Database, Statement};
use serde_json::Value;

#[tokio::test]
async fn sqlite_to_postgres_supports_nonpositive_ids_and_resets_sequence_to_first_positive() {
    let (_source_guard, source) = temp_sqlite_url("migration-zero-id");
    let db = seed_database(&source, 0).await;
    db.execute_unprepared_sql(&account_sql(0, "zero", "2026-11-28T00:00:00Z"), None)
        .await
        .unwrap();
    db.close().await.unwrap();
    let target = crate::common::database::postgres_test_database_url().await;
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

#[tokio::test]
async fn mysql_preserves_zero_ids_and_rejects_nontransactional_checkpoints() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-zero");
    let source_db = seed_database(&source, 0).await;
    source_db
        .execute_unprepared_sql(&account_sql(0, "zero", "2026-11-28T00:00:00Z"), None)
        .await
        .unwrap();
    source_db.close().await.unwrap();
    let target = crate::common::database::mysql_test_database_url().await;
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
    // The copy carries the fixture's rows: the account plus the two user
    // groups `seed_database` inserts unconditionally (the default and the VIP
    // group, #345).
    assert_eq!(report["data"]["totals"]["target_rows"], 3);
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
    let target = crate::common::database::mysql_test_database_url().await;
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
async fn mysql_timestamp_precision_zero_rejects_fractional_values() {
    let (_guard, source) = temp_sqlite_url("migration-precision-source");
    let db = seed_database(&source, 1).await;
    let target = crate::common::database::mysql_test_database_url().await;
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
    let target = crate::common::database::postgres_test_database_url().await;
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
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn mysql_json_refuses_numeric_rewrite_and_preserves_exact_integers() {
    let (_guard, source) = temp_sqlite_url("migration-mysql-json-precision");
    let source_db = seed_database(&source, 1).await;
    let target = crate::common::database::mysql_test_database_url().await;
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
async fn postgres_generated_columns_are_computed_by_the_target() {
    let (_guard, sqlite) = temp_sqlite_url("migration-generated-seed");
    seed_database(&sqlite, 1).await.close().await.unwrap();
    let source = crate::common::database::postgres_test_database_url().await;
    assert_ready_report(&run_migration(&sqlite, &source, &[]).await);
    let target = crate::common::database::postgres_test_database_url().await;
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
async fn invalid_boolean_values_roll_back_the_batch_on_sqlite_and_mysql_sources() {
    let (_guard, source) = temp_sqlite_url("migration-bool-source");
    let db = seed_database(&source, 1).await;
    let mysql = crate::common::database::mysql_test_database_url().await;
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
async fn postgres_nan_cannot_silently_become_sqlite_null() {
    let (_fixture_guard, fixture) = temp_sqlite_url("migration-nan-fixture");
    seed_database(&fixture, 1).await.close().await.unwrap();
    let source = crate::common::database::postgres_test_database_url().await;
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
    let target = crate::common::database::postgres_test_database_url().await;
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
    let source = crate::common::database::mysql_test_database_url().await;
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
