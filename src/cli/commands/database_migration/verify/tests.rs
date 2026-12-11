use super::*;

#[tokio::test]
async fn sqlite_primary_key_uses_its_index_collation_once() {
    let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
    for sql in [
        "CREATE TABLE users (id TEXT COLLATE NOCASE NOT NULL, PRIMARY KEY(id COLLATE BINARY))",
        "INSERT INTO users VALUES ('A'),('a')",
        "CREATE TABLE user_profiles (id INTEGER PRIMARY KEY)",
    ] {
        db.execute_unprepared(sql).await.unwrap();
    }
    let plans = ["users", "user_profiles"].map(|name| TablePlan {
        name: name.into(),
        columns: vec![],
        primary_key: vec!["id".into()],
        source_rows: if name == "users" { 2 } else { 0 },
        sequence_reset: false,
    });
    let indexes = load_sqlite_unique_indexes(&db, &plans).await.unwrap();
    assert_eq!(indexes.len(), 2);
    for index in indexes {
        assert!(index.is_primary);
        assert_eq!(index.columns, ["id"]);
        if index.table == "users" {
            assert_eq!(index.collations, ["BINARY"]);
        }
        assert_eq!(
            count_duplicate_groups(
                &db,
                DbBackend::Sqlite,
                &index.table,
                &index.columns,
                &index.collations,
            )
            .await
            .unwrap(),
            0
        );
    }
    db.close().await.unwrap();
}

#[test]
fn custom_sqlite_collation_is_not_treated_as_default_unique_semantics() {
    assert!(index_collations_match(
        DbBackend::Sqlite,
        DbBackend::Sqlite,
        &["NOCASE".into()],
        &["nocase".into()],
    ));
    assert!(!index_collations_match(
        DbBackend::Sqlite,
        DbBackend::Sqlite,
        &["NOCASE".into()],
        &["BINARY".into()],
    ));
    assert!(!index_collations_match(
        DbBackend::Sqlite,
        DbBackend::Postgres,
        &["NOCASE".into()],
        &[],
    ));
}

#[test]
fn required_index_distinguishes_literals_operators_and_quoted_identifiers() {
    let normalized_index_definition =
        |definition: &str| normalized_index_definition(DbBackend::Sqlite, definition);
    let bare = "CREATE UNIQUE INDEX idx ON contact_verification_tokens(user_id,channel,purpose,CASE WHEN consumed_at IS NULL THEN 1 ELSE NULL END)";
    let quoted = "CREATE UNIQUE INDEX \"idx\" ON `contact_verification_tokens`([user_id],channel,purpose,CASE WHEN \"consumed_at\" IS NULL THEN 1 ELSE NULL END)";
    assert_eq!(
        normalized_index_definition(bare).unwrap(),
        normalized_index_definition(quoted).unwrap()
    );
    assert_ne!(
        normalized_index_definition(bare).unwrap(),
        normalized_index_definition(&bare.replace("IS NULL", "IS \"NULL\"")).unwrap()
    );
    for expression in [
        "'consumed_at'",
        "consumed_at+0",
        "consumed_at/*comment*/",
        "consumed_at||''",
    ] {
        assert!(normalized_index_definition(&bare.replace("consumed_at", expression)).is_err());
    }
}

#[test]
fn postgres_quoted_identifier_case_is_significant() {
    let normalize = |value: &str| normalized_index_definition(DbBackend::Postgres, value).unwrap();
    assert_eq!(normalize("consumed_at"), normalize("\"consumed_at\""));
    assert_ne!(normalize("consumed_at"), normalize("\"Consumed_At\""));
}

#[tokio::test]
async fn sqlite_implicit_composite_references_and_parent_collation_are_checked() {
    let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
    for sql in [
        "PRAGMA foreign_keys=OFF",
        "CREATE TABLE users (a TEXT COLLATE BINARY,b INT, PRIMARY KEY(a,b))",
        "CREATE TABLE user_profiles (a TEXT COLLATE NOCASE,b INT, FOREIGN KEY(a,b) REFERENCES users)",
        "INSERT INTO users VALUES ('A',1)",
        "INSERT INTO user_profiles VALUES ('A',1),('a',1),('B',NULL)",
    ] {
        db.execute_unprepared(sql).await.unwrap();
    }
    let plans = [TablePlan {
        name: "user_profiles".into(),
        columns: vec![],
        primary_key: vec![],
        source_rows: 3,
        sequence_reset: false,
    }];
    let keys = load_foreign_keys(&db, DbBackend::Sqlite, &plans)
        .await
        .unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].referenced_columns, ["a", "b"]);
    assert_eq!(
        count_foreign_key_violations(&db, DbBackend::Sqlite, &keys[0])
            .await
            .unwrap(),
        1
    );
    db.execute_unprepared("DROP TABLE user_profiles")
        .await
        .unwrap();
    db.execute_unprepared("CREATE TABLE user_profiles (a TEXT, FOREIGN KEY(a) REFERENCES users)")
        .await
        .unwrap();
    assert!(
        load_foreign_keys(&db, DbBackend::Sqlite, &plans)
            .await
            .unwrap_err()
            .message()
            .contains("primary key length")
    );
    db.close().await.unwrap();
}

#[test]
fn table_report_reuses_the_verified_count_observation() {
    let mut verification = VerificationReport::default();
    verification.target_row_counts.insert("users".into(), 99);
    let mut reports = vec![super::super::model::TableReport {
        name: "users".into(),
        primary_key: vec!["id".into()],
        source_rows: 100,
        target_rows: 0,
        copied_rows: 0,
        sequence_reset: false,
    }];
    populate_report_counts(&verification, &mut reports).unwrap();
    assert_eq!(reports[0].target_rows, 99);
}

#[tokio::test]
async fn composite_foreign_keys_match_one_parent_and_skip_any_null_component() {
    let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
    db.execute_unprepared("PRAGMA foreign_keys=OFF")
        .await
        .unwrap();
    db.execute_unprepared("CREATE TABLE users (a BIGINT, b BIGINT, PRIMARY KEY(a,b))")
        .await
        .unwrap();
    db.execute_unprepared(
        "CREATE TABLE user_profiles (a BIGINT,b BIGINT, FOREIGN KEY(a,b) REFERENCES users(a,b))",
    )
    .await
    .unwrap();
    db.execute_unprepared("INSERT INTO users VALUES (1,10),(2,20)")
        .await
        .unwrap();
    db.execute_unprepared("INSERT INTO user_profiles VALUES (1,20),(1,10),(NULL,20),(1,NULL)")
        .await
        .unwrap();
    let plans = vec![TablePlan {
        name: "user_profiles".into(),
        columns: vec![],
        primary_key: vec![],
        source_rows: 4,
        sequence_reset: false,
    }];
    let keys = load_foreign_keys(&db, DbBackend::Sqlite, &plans)
        .await
        .unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].columns, ["a", "b"]);
    assert_eq!(
        count_foreign_key_violations(&db, DbBackend::Sqlite, &keys[0])
            .await
            .unwrap(),
        1
    );
    let mut verification = VerificationReport {
        checked: true,
        constraint_checks_performed: true,
        expected_foreign_keys: 2,
        checked_foreign_keys: 1,
        ..Default::default()
    };
    assert!(!verification_ready(&verification));
    verification.checked_foreign_keys = 2;
    assert!(verification_ready(&verification));
    verification.constraint_checks_performed = false;
    assert!(!verification_ready(&verification));
    verification.constraint_checks_performed = true;
    verification.checked = false;
    assert!(!verification_ready(&verification));
}

#[test]
fn restrict_and_no_action_are_one_action_only_when_a_side_is_mysql() {
    use super::foreign_keys::ForeignKeyAction::{Cascade, NoAction, Restrict};
    use sea_orm::DatabaseBackend::{MySql, Postgres, Sqlite};

    for (source, target, same) in [
        (Sqlite, MySql, true),
        (Postgres, MySql, true),
        (MySql, Sqlite, true),
        (MySql, Postgres, true),
        (MySql, MySql, true),
        (Sqlite, Postgres, false),
        (Postgres, Sqlite, false),
        (Sqlite, Sqlite, false),
        (Postgres, Postgres, false),
    ] {
        assert_eq!(
            Restrict.kept_by(NoAction, source, target),
            same,
            "{source:?} -> {target:?}"
        );
        assert_eq!(
            NoAction.kept_by(Restrict, source, target),
            same,
            "{source:?} -> {target:?}"
        );
        assert!(Restrict.kept_by(Restrict, source, target));
        assert!(!Restrict.kept_by(Cascade, source, target));
        assert!(!Cascade.kept_by(NoAction, source, target));
    }
}

#[tokio::test]
async fn a_sqlite_restrict_key_matches_the_same_key_read_from_mysql() {
    use std::collections::BTreeMap;

    use sea_orm::{MockDatabase, Value};

    let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
    for sql in [
        "CREATE TABLE users (id INTEGER PRIMARY KEY)",
        "CREATE TABLE user_profiles (id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE RESTRICT)",
    ] {
        db.execute_unprepared(sql).await.unwrap();
    }
    let plans = [TablePlan {
        name: "user_profiles".into(),
        columns: vec![],
        primary_key: vec!["id".into()],
        source_rows: 0,
        sequence_reset: false,
    }];
    let source = load_foreign_keys(&db, DbBackend::Sqlite, &plans)
        .await
        .unwrap();
    assert_eq!(source.len(), 1);
    // MySQL 8 reports the declared RESTRICT; a key declared NO ACTION is the same action there.
    for delete_rule in ["RESTRICT", "NO ACTION"] {
        // Mock rows read by index in key order, hence the numbered names.
        let key_columns = BTreeMap::from([
            ("c0_table_name", Value::from("user_profiles")),
            ("c1_constraint_name", Value::from("fk_user_profiles_users")),
            ("c2_column_name", Value::from("id")),
            ("c3_referenced_table_name", Value::from("users")),
            ("c4_referenced_column_name", Value::from("id")),
            ("c5_delete_rule", Value::from(delete_rule)),
            ("c6_update_rule", Value::from("NO ACTION")),
        ]);
        let mysql = MockDatabase::new(DbBackend::MySql)
            .append_query_results([vec![BTreeMap::from([("count", Value::from(0_i64))])]])
            .append_query_results([vec![key_columns]])
            .into_connection();
        let target = load_foreign_keys(&mysql, DbBackend::MySql, &plans)
            .await
            .unwrap();
        assert_eq!(target.len(), 1);
        assert!(
            target[0].matches(&source[0], DbBackend::Sqlite, DbBackend::MySql),
            "{delete_rule}"
        );
    }
    db.close().await.unwrap();
}
