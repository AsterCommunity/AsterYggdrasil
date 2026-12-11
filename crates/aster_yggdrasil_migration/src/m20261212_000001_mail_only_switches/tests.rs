use std::collections::BTreeMap;

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection};

use super::{KEY, MAIL_ONLY_SWITCHES, Migration, TABLE, VALUE, stored_values};
use crate::Migrator;
use crate::test_support::{client_secret_keys, system_clock, test_database};

const ACTIVATION: &str = "auth_register_activation_enabled";
const EMAIL_CODES: &str = "auth_email_code_login_enabled";

async fn store(db: &DatabaseConnection, rows: &[(&str, &str)]) {
    for (key, value) in rows {
        let insert = Query::insert()
            .into_table(Alias::new(TABLE))
            .columns([
                Alias::new(KEY),
                Alias::new(VALUE),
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

async fn switches(db: &DatabaseConnection) -> BTreeMap<String, String> {
    stored_values(db, &MAIL_ONLY_SWITCHES)
        .await
        .unwrap()
        .into_iter()
        .collect()
}

/// The upgrade on a database holding `rows` (written after the product's migrations, as an
/// earlier release's settings), returning the mail-only switches as stored afterwards.
async fn upgrade(prefix: &str, rows: &[(&str, &str)]) -> BTreeMap<String, String> {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    Migrator::run(&db, system_clock(), &client_secret_keys())
        .await
        .unwrap();
    store(&db, rows).await;
    Migration.up(&SchemaManager::new(&db)).await.unwrap();
    let stored = switches(&db).await;
    // A second run finds nothing more to change.
    Migration.up(&SchemaManager::new(&db)).await.unwrap();
    assert_eq!(switches(&db).await, stored);
    db.close().await.unwrap();
    database.cleanup().await;
    stored
}

fn expected(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
    rows.iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[tokio::test]
async fn the_switches_stored_on_without_mail_are_turned_off() {
    let stored = upgrade(
        "ygg_mail_only_off",
        &[
            (ACTIVATION, "true"),
            (EMAIL_CODES, "true"),
            // Half a configuration is not a configuration.
            ("mail_smtp_host", "smtp.example.com"),
            ("mail_from_address", " "),
        ],
    )
    .await;
    assert_eq!(
        stored,
        expected(&[(ACTIVATION, "false"), (EMAIL_CODES, "false")])
    );
}

#[tokio::test]
async fn only_a_switch_stored_on_changes() {
    let stored = upgrade(
        "ygg_mail_only_one",
        &[(ACTIVATION, "true"), (EMAIL_CODES, "false")],
    )
    .await;
    assert_eq!(
        stored,
        expected(&[(ACTIVATION, "false"), (EMAIL_CODES, "false")])
    );
}

#[tokio::test]
async fn nothing_changes_with_mail_configured() {
    let stored = upgrade(
        "ygg_mail_only_mail",
        &[
            (ACTIVATION, "true"),
            (EMAIL_CODES, "true"),
            ("mail_smtp_host", "smtp.example.com"),
            ("mail_from_address", "noreply@example.com"),
        ],
    )
    .await;
    assert_eq!(
        stored,
        expected(&[(ACTIVATION, "true"), (EMAIL_CODES, "true")])
    );
}

#[tokio::test]
async fn nothing_changes_without_a_switch_stored_on() {
    let stored = upgrade("ygg_mail_only_absent", &[(ACTIVATION, "false")]).await;
    assert_eq!(stored, expected(&[(ACTIVATION, "false")]));
    let stored = upgrade("ygg_mail_only_none", &[]).await;
    assert!(stored.is_empty());
}
