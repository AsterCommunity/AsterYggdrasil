#![expect(
    clippy::indexing_slicing,
    reason = "Tests index fixture maps with fixed setting keys."
)]

use std::collections::BTreeMap;

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection, StatementBuilder};

use aster_forge_test::database::TestDatabase;

use aster_forge_db_migration::testing::ProductMigrationStop;

use super::Migration;
use crate::Migrator;
use crate::secrets::{
    SETTING_KEY, SETTING_VALUE, SETTINGS, STAGED, SealedSecretSubject, SealedSetting,
};
use crate::test_support::{migrate_until, secret_keys, system_clock, test_database};

/// This migration, by name.
const MIGRATION: &str = "m20261212_000002_stage_sealed_settings";

const SMTP: &str = "mail_smtp_password";
const SIGNING: &str = "yggdrasil_signature_private_key";
const PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIfixture\n-----END PRIVATE KEY-----\n";

async fn store(db: &DatabaseConnection, rows: &[(&str, &str)]) {
    for (key, value) in rows {
        let insert = Query::insert()
            .into_table(Alias::new(SETTINGS))
            .columns([
                Alias::new(SETTING_KEY),
                Alias::new(SETTING_VALUE),
                Alias::new("category"),
                Alias::new("description"),
                Alias::new("updated_at"),
            ])
            .values_panic([
                (*key).into(),
                (*value).into(),
                "".into(),
                "".into(),
                Expr::current_timestamp(),
            ])
            .to_owned();
        db.execute(&insert).await.unwrap();
    }
}

async fn stored(db: &DatabaseConnection) -> BTreeMap<String, String> {
    let select = Query::select()
        .columns([Alias::new(SETTING_KEY), Alias::new(SETTING_VALUE)])
        .from(Alias::new(SETTINGS))
        .and_where(Expr::col(Alias::new(SETTING_KEY)).is_in([SMTP, SIGNING]))
        .to_owned();
    db.query_all_raw(StatementBuilder::build(&select, &db.get_database_backend()))
        .await
        .unwrap()
        .into_iter()
        .map(|row| {
            (
                row.try_get_by_index(0).unwrap(),
                row.try_get_by_index(1).unwrap(),
            )
        })
        .collect()
}

async fn has_staged(db: &DatabaseConnection) -> bool {
    SchemaManager::new(db).has_table(STAGED).await.unwrap()
}

fn opened(setting: SealedSetting, envelope: &str) -> String {
    secret_keys()
        .open(&SealedSecretSubject::Setting(setting), envelope)
        .unwrap()
}

/// A database a release before the sealing left with `rows`, upgraded through this migration:
/// the values are staged, the second step of [`Migrator::run`] has not sealed them yet.
async fn staged_database(
    prefix: &str,
    rows: &[(&str, &str)],
) -> (TestDatabase, DatabaseConnection) {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    store(&db, rows).await;
    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    (database, db)
}

#[tokio::test]
async fn set_values_are_staged_emptied_and_sealed_by_the_next_run() {
    let (database, db) = staged_database(
        "ygg_sealed_settings",
        &[(SMTP, " p@ss word "), (SIGNING, PEM)],
    )
    .await;

    // Between the steps: nothing readable is stored, both await their seal.
    assert_eq!(
        stored(&db).await,
        BTreeMap::from([
            (SMTP.to_owned(), String::new()),
            (SIGNING.to_owned(), String::new())
        ])
    );
    assert!(has_staged(&db).await);

    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    let sealed = stored(&db).await;
    assert!(!has_staged(&db).await);
    assert!(!sealed[SMTP].contains("p@ss"));
    assert_eq!(
        opened(SealedSetting::SmtpPassword, &sealed[SMTP]),
        " p@ss word "
    );
    assert_eq!(
        opened(SealedSetting::SignaturePrivateKey, &sealed[SIGNING]),
        PEM
    );

    // A rerun leaves every stored byte as it is.
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert_eq!(stored(&db).await, sealed);
    db.close().await.unwrap();
    database.cleanup().await;
}

#[tokio::test]
async fn empty_and_blank_values_stay_not_configured() {
    let (database, db) = staged_database(
        "ygg_sealed_settings_empty",
        &[(SMTP, ""), (SIGNING, "  \n")],
    )
    .await;
    assert!(!has_staged(&db).await, "nothing to seal");
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert_eq!(
        stored(&db).await,
        BTreeMap::from([
            (SMTP.to_owned(), String::new()),
            (SIGNING.to_owned(), String::new())
        ])
    );
    db.close().await.unwrap();
    database.cleanup().await;
}

/// The migration stopped after staging, before emptying (MySQL commits each statement): its
/// rerun stages nothing twice, and the seal takes each value once.
#[tokio::test]
async fn a_rerun_after_staging_seals_each_value_once() {
    let (database, db) = staged_database("ygg_sealed_settings_rerun", &[(SMTP, "secret")]).await;
    // Put the plaintext back as if the emptying had not run, then run the migration again.
    #[expect(
        clippy::disallowed_methods,
        reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
    )]
    let restore = Query::update()
        .table(Alias::new(SETTINGS))
        .value(Alias::new(SETTING_VALUE), "secret")
        .and_where(Expr::col(Alias::new(SETTING_KEY)).eq(SMTP))
        .to_owned();
    db.execute(&restore).await.unwrap();
    Migration.up(&SchemaManager::new(&db)).await.unwrap();
    let count = db
        .query_one_raw(StatementBuilder::build(
            &Query::select()
                .expr(Func::count(Expr::col(Asterisk)))
                .from(Alias::new(STAGED))
                .to_owned(),
            &db.get_database_backend(),
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index::<i64>(0)
        .unwrap();
    assert_eq!(count, 1);

    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert_eq!(
        opened(SealedSetting::SmtpPassword, &stored(&db).await[SMTP]),
        "secret"
    );
    db.close().await.unwrap();
    database.cleanup().await;
}
