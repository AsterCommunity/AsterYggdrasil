use std::collections::BTreeMap;

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{
    ConnectionTrait, DatabaseConnection, Statement, StatementBuilder,
};

use aster_forge_db_migration::testing::ProductMigrationStop;
use aster_forge_test::database::TestDatabase;

use crate::Migrator;
use crate::secrets::{CLIENT_TOKEN, STAGED, YGGDRASIL_SESSION_EXTRAS};
use crate::test_support::{migrate_until, secret_keys, system_clock, test_database};

/// This migration, by name.
const MIGRATION: &str = "m20261220_000001_seal_client_tokens";

/// The length of the longest token the pre-sealing column could hold: its envelope is the
/// widest value the widened column must take.
const LONG_TOKEN_LEN: usize = 255;

async fn upgrade(prefix: &str, tokens: &[&str]) -> (TestDatabase, DatabaseConnection) {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    for (index, token) in tokens.iter().enumerate() {
        insert_extras(&db, index, token).await;
    }
    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    (database, db)
}

/// A beta.3-shaped extras row: an account, its bearer session, and the plaintext token beside
/// it.
async fn insert_extras(db: &DatabaseConnection, index: usize, client_token: &str) {
    let now = Expr::current_timestamp();
    let public_id = format!("test-public-{index}");
    let account = Query::insert()
        .into_table(Alias::new("aster_forge_auth_accounts"))
        .columns([
            Alias::new("public_id"),
            Alias::new("username"),
            Alias::new("status"),
            Alias::new("must_change_password"),
            Alias::new("session_version"),
            Alias::new("created_at"),
            Alias::new("updated_at"),
        ])
        .values_panic([
            public_id.clone().into(),
            format!("tester{index}").into(),
            "active".into(),
            false.into(),
            1_i64.into(),
            now.clone(),
            now.clone(),
        ])
        .to_owned();
    db.execute(&account).await.unwrap();
    let account_id: i64 = scalar(
        db,
        &format!("SELECT id FROM aster_forge_auth_accounts WHERE public_id = '{public_id}'"),
    )
    .await;
    let session = Query::insert()
        .into_table(Alias::new("aster_forge_auth_sessions"))
        .columns([
            Alias::new("id"),
            Alias::new("account_id"),
            Alias::new("session_version"),
            Alias::new("restriction"),
            Alias::new("signed_in_at"),
            Alias::new("created_at"),
            Alias::new("refresh_expires_at"),
            Alias::new("kind"),
            Alias::new("token_hash"),
        ])
        .values_panic([
            format!("session-{index}").into(),
            account_id.into(),
            1_i64.into(),
            "none".into(),
            now.clone(),
            now.clone(),
            now.clone(),
            "bearer".into(),
            // 64 characters, unique per row: the column is unique.
            format!("{index:064}").into(),
        ])
        .to_owned();
    db.execute(&session).await.unwrap();
    let extras = Query::insert()
        .into_table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
        .columns([Alias::new("session_id"), Alias::new(CLIENT_TOKEN)])
        .values_panic([format!("session-{index}").into(), (*client_token).into()])
        .to_owned();
    db.execute(&extras).await.unwrap();
}

/// The first column of a one-row select.
async fn scalar(db: &DatabaseConnection, sql: &str) -> i64 {
    db.query_one_raw(Statement::from_string(
        db.get_database_backend(),
        sql.to_owned(),
    ))
    .await
    .unwrap()
    .expect("the row exists")
    .try_get_by_index::<i64>(0)
    .unwrap()
}

async fn stored(db: &DatabaseConnection) -> BTreeMap<String, String> {
    let select = Query::select()
        .columns([Alias::new("session_id"), Alias::new(CLIENT_TOKEN)])
        .from(Alias::new(YGGDRASIL_SESSION_EXTRAS))
        .to_owned();
    db.query_all_raw(StatementBuilder::build(&select, &db.get_database_backend()))
        .await
        .unwrap()
        .into_iter()
        .map(|row| {
            (
                row.try_get_by_index::<String>(0).unwrap(),
                row.try_get_by_index::<String>(1).unwrap(),
            )
        })
        .collect()
}

async fn has_staged(db: &DatabaseConnection) -> bool {
    SchemaManager::new(db).has_table(STAGED).await.unwrap()
}

fn opened(session_id: &str, envelope: &str) -> String {
    secret_keys()
        .open(
            &crate::secrets::SealedSecretSubject::ClientToken {
                session_id: session_id.to_owned(),
            },
            envelope,
        )
        .unwrap()
}

/// A database a beta.3 release left with plaintext tokens, upgraded: the tokens are staged, the
/// second step of [`Migrator::run`] has not sealed them yet.
#[tokio::test]
async fn plaintext_tokens_are_staged_emptied_and_sealed_by_the_next_run() {
    let long_token = "a".repeat(LONG_TOKEN_LEN);
    let (database, db) = upgrade(
        "ygg_seal_client_tokens",
        &["launcher-client-token", &long_token],
    )
    .await;

    // Between the steps: no plaintext is stored, both await their seal.
    let emptied = stored(&db).await;
    assert_eq!(
        emptied.values().map(String::as_str).collect::<Vec<_>>(),
        vec!["", ""]
    );
    assert!(has_staged(&db).await);

    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    let sealed = stored(&db).await;
    assert!(!has_staged(&db).await);
    for (session_id, plaintext) in [
        ("session-0", "launcher-client-token".to_owned()),
        ("session-1", long_token),
    ] {
        let envelope = sealed
            .get(session_id)
            .expect("the session's extras row is stored");
        assert!(!envelope.contains(&plaintext), "plaintext is stored");
        assert_eq!(opened(session_id, envelope), plaintext);
    }

    // A rerun leaves every stored byte as it is.
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert_eq!(stored(&db).await, sealed);
    db.close().await.unwrap();
    database.cleanup().await;
}

/// A fresh install has no extras rows: the migration runs over nothing and stages nothing.
#[tokio::test]
async fn a_fresh_install_stages_nothing() {
    let (database, db) = upgrade("ygg_seal_client_tokens_empty", &[]).await;
    assert!(!has_staged(&db).await, "nothing to seal");
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert!(stored(&db).await.is_empty());
    db.close().await.unwrap();
    database.cleanup().await;
}
