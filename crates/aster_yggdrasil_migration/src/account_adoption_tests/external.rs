//! The external sign-in part of the adoption: the linked identities in Forge's identity table, the
//! provider rows reshaped for Forge's policy, and their client secrets staged by the migration and
//! sealed by the second step of `Migrator::run`.
#![expect(
    clippy::indexing_slicing,
    reason = "Tests slice freshly read rows and fixed-size assertion data."
)]

use aster_forge_auth::AccountId;
use aster_forge_auth::external::store::{
    ExternalIdentityStore, IdentityNamespace, IdentitySubject, ProviderId,
};
use aster_forge_db::schema::ForgeStore as _;
use sea_orm_migration::SchemaManager;
use sea_orm_migration::sea_orm::{ConnectionTrait as _, DatabaseConnection, Statement};

use super::database::{
    Database, has_table, migrate, migrate_without_seal, migrations_error, scalar,
};
use super::state::Before;
use super::upgrade::legacy_database;
use crate::adoption_fixture::{self, NewProvider};
use crate::secrets::{PROVIDERS, STAGED, SealedSecretSubject, SecretKeys};
use crate::test_support::secret_keys;

/// The legacy providers: every switch combination that matters, and an empty secret.
fn providers() -> [NewProvider; 3] {
    [
        NewProvider {
            id: 1,
            kind: "github",
            enabled: true,
            auto_provision: true,
            auto_link: true,
            client_secret: Some("github-client-secret"),
            subject_claim: None,
        },
        NewProvider {
            id: 2,
            kind: "generic_oauth2",
            enabled: false,
            auto_provision: false,
            auto_link: false,
            client_secret: Some("oauth-client-secret"),
            subject_claim: Some("sub"),
        },
        NewProvider {
            id: 3,
            kind: "oidc",
            enabled: true,
            auto_provision: false,
            auto_link: true,
            client_secret: Some(""),
            subject_claim: None,
        },
    ]
}

/// The legacy database of `upgrade::users` with the providers and two linked identities: the
/// unverified account 3 (it keeps no password) and account 2.
async fn external_database(prefix: &str) -> Database {
    let database = legacy_database(prefix).await;
    for provider in providers() {
        adoption_fixture::provider(&database.db, &provider).await;
    }
    adoption_fixture::identity(&database.db, 7, 3, 1).await;
    adoption_fixture::identity(&database.db, 8, 2, 2).await;
    database
}

/// `(id, kind, client id, enabled, account creation, subject claim, email claim)` of every
/// provider.
type ProviderRow = (
    i64,
    String,
    String,
    bool,
    String,
    Option<String>,
    Option<String>,
);

async fn provider_rows(db: &DatabaseConnection) -> Vec<ProviderRow> {
    db.query_all_raw(Statement::from_string(
        db.get_database_backend(),
        format!(
            "SELECT id, provider_kind, client_id, enabled, account_creation, subject_claim, \
             email_claim FROM {PROVIDERS} ORDER BY id"
        ),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get_by_index(0).unwrap(),
            row.try_get_by_index(1).unwrap(),
            row.try_get_by_index(2).unwrap(),
            row.try_get_by_index(3).unwrap(),
            row.try_get_by_index(4).unwrap(),
            row.try_get_by_index(5).unwrap(),
            row.try_get_by_index(6).unwrap(),
        )
    })
    .collect()
}

/// The stored envelope of every provider.
async fn sealed_envelopes(db: &DatabaseConnection) -> Vec<(i64, Option<String>)> {
    db.query_all_raw(Statement::from_string(
        db.get_database_backend(),
        format!("SELECT id, sealed_client_secret FROM {PROVIDERS} ORDER BY id"),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get_by_index(0).unwrap(),
            row.try_get_by_index(1).unwrap(),
        )
    })
    .collect()
}

/// The sealed secret of every provider, opened with `keys`.
pub(super) async fn opened_secrets(
    db: &DatabaseConnection,
    keys: &SecretKeys,
) -> Vec<(i64, Option<String>)> {
    db.query_all_raw(Statement::from_string(
        db.get_database_backend(),
        format!("SELECT id, sealed_client_secret FROM {PROVIDERS} ORDER BY id"),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        let id: i64 = row.try_get_by_index(0).unwrap();
        let envelope: Option<String> = row.try_get_by_index(1).unwrap();
        let secret = envelope.map(|envelope| {
            keys.open(
                &SealedSecretSubject::ProviderClientSecret { provider_id: id },
                &envelope,
            )
            .unwrap()
        });
        (id, secret)
    })
    .collect()
}

fn row(
    id: i64,
    kind: &str,
    enabled: bool,
    creation: &str,
    subject: Option<&str>,
    email: Option<&str>,
) -> ProviderRow {
    (
        id,
        kind.to_owned(),
        format!("client-{id}"),
        enabled,
        creation.to_owned(),
        subject.map(str::to_owned),
        email.map(str::to_owned),
    )
}

#[tokio::test]
async fn an_upgrade_imports_the_identities_and_seals_the_provider_secrets() {
    // A run that stopped between its two steps: migrated, nothing sealed yet.
    let database = external_database("ygg_adoption_external").await;
    let db = &database.db;
    let before = Before::read(db).await;
    assert_eq!(before.identities.len(), 2);

    let ready = migrate_without_seal(db).await.unwrap();

    // Every account, key and identity as before; account 3 is linked, so it keeps no password.
    before.assert_adopted(db).await;
    let identities = ExternalIdentityStore::connect(&ready, ()).unwrap();
    let jack = identities
        .find(
            &IdentityNamespace::new("https://github.com").unwrap(),
            &IdentitySubject::new("subject-7").unwrap(),
        )
        .await
        .unwrap()
        .expect("identity 7 is linked");
    assert_eq!(
        (jack.id.get(), jack.account, jack.provider),
        (7, AccountId::new(3), ProviderId::new(1))
    );
    assert_eq!(jack.email_snapshot.as_deref(), Some("linked7@example.org"));

    assert_eq!(
        provider_rows(db).await,
        vec![
            row(1, "github", true, "immediate", None, None),
            row(
                2,
                "generic_oauth2",
                false,
                "after_mail_confirmation",
                Some("sub"),
                Some("email")
            ),
            row(3, "oidc", true, "after_mail_confirmation", None, None),
        ]
    );
    let manager = SchemaManager::new(db);
    for column in [
        "client_secret",
        "auto_provision_enabled",
        "auto_link_verified_email_enabled",
        "require_email_verified",
    ] {
        assert!(
            !manager.has_column(PROVIDERS, column).await.unwrap(),
            "{column} dropped"
        );
    }
    assert_eq!(
        scalar(
            db,
            &format!(
                "SELECT COUNT(*) FROM {PROVIDERS} WHERE authoritative_domains IS NULL \
                 AND trusted_tenant IS NULL AND sealed_client_secret IS NULL"
            )
        )
        .await,
        3,
        "nothing is trusted or sealed by the migration"
    );
    assert_eq!(
        scalar(db, &format!("SELECT COUNT(*) FROM {STAGED}")).await,
        2,
        "the two non-empty secrets await their seal"
    );

    // The next run seals every staged secret once and drops the staging table.
    migrate(db).await.unwrap();
    let keys = secret_keys();
    assert_eq!(
        opened_secrets(db, &keys).await,
        vec![
            (1, Some("github-client-secret".to_owned())),
            (2, Some("oauth-client-secret".to_owned())),
            (3, None),
        ]
    );
    assert!(!has_table(db, STAGED).await);
    assert_eq!(
        scalar(db, &format!("SELECT COUNT(*) FROM {PROVIDERS}")).await,
        3
    );
    // Every later run changes nothing: the envelopes stay byte for byte.
    let envelopes = sealed_envelopes(db).await;
    migrate(db).await.unwrap();
    before.assert_adopted(db).await;
    assert_eq!(sealed_envelopes(db).await, envelopes);
    assert!(!has_table(db, STAGED).await);
    database.cleanup().await;
}

/// The seal stopped after one provider's row was written but before its staging row went (MySQL
/// commits each statement): the next run keeps that envelope and seals the rest.
#[tokio::test]
async fn a_seal_stopped_halfway_continues() {
    let database = external_database("ygg_adoption_seal_again").await;
    let db = &database.db;
    migrate_without_seal(db).await.unwrap();
    let keys = secret_keys();
    let first = keys
        .seal(
            &SealedSecretSubject::ProviderClientSecret { provider_id: 1 },
            "github-client-secret",
        )
        .unwrap();
    db.execute_raw(Statement::from_string(
        db.get_database_backend(),
        format!("UPDATE {PROVIDERS} SET sealed_client_secret = '{first}' WHERE id = 1"),
    ))
    .await
    .unwrap();

    migrate(db).await.unwrap();

    assert_eq!(
        scalar(
            db,
            &format!(
                "SELECT COUNT(*) FROM {PROVIDERS} WHERE id = 1 AND sealed_client_secret = '{first}'"
            )
        )
        .await,
        1,
        "the envelope written before the crash stays"
    );
    assert_eq!(
        opened_secrets(db, &keys).await[..2],
        [
            (1, Some("github-client-secret".to_owned())),
            (2, Some("oauth-client-secret".to_owned())),
        ]
    );
    assert!(!has_table(db, STAGED).await);
    database.cleanup().await;
}

/// A seal that fails fails the whole run, naming the staged secrets, and leaves them staged
/// (never dropped, never half-read) for the next run.
#[tokio::test]
async fn a_failed_seal_fails_the_run_and_keeps_the_secrets_staged() {
    let database = external_database("ygg_adoption_seal_fails").await;
    let db = &database.db;
    migrate_without_seal(db).await.unwrap();
    // A staged row the seal cannot read: the step fails on the database.
    let backend = db.get_database_backend();
    for sql in [
        format!("DROP TABLE {STAGED}"),
        format!(
            "CREATE TABLE {STAGED} (purpose VARCHAR(32) NOT NULL, subject VARCHAR(191) NOT NULL, \
             secret TEXT NULL, PRIMARY KEY (purpose, subject))"
        ),
        format!(
            "INSERT INTO {STAGED} (purpose, subject, secret) \
             VALUES ('provider_client_secret', '1', NULL)"
        ),
    ] {
        db.execute_raw(Statement::from_string(backend, sql))
            .await
            .unwrap();
    }

    let error = migrate(db).await.unwrap_err();

    assert!(
        matches!(error, crate::MigrateError::SealStagedSecrets(_)),
        "{error:?}"
    );
    assert!(error.to_string().contains("not sealed yet"), "{error}");
    assert_eq!(
        scalar(db, &format!("SELECT COUNT(*) FROM {STAGED}")).await,
        1
    );
    assert!(
        sealed_envelopes(db)
            .await
            .iter()
            .all(|(_, envelope)| envelope.is_none())
    );
    database.cleanup().await;
}

/// MANIFEST §7 on the pre-adoption database: both providers keep their kind, client id,
/// enablement and claims, and a secret that opens to the original; Jack's link survives.
#[tokio::test]
#[ignore = "needs a restored pre-adoption database: scripts/check-seeded-adoption.sh"]
async fn seeded_external_auth_survives_with_its_secrets_sealed() {
    let db = crate::test_support::seeded_database().await;

    let ready = migrate(&db)
        .await
        .unwrap_or_else(|error| panic!("{}", migrations_error(error).operator_detail()));

    let identities = ExternalIdentityStore::connect(&ready, ()).unwrap();
    let jack = identities
        .find(
            &IdentityNamespace::new("https://github.com").unwrap(),
            &IdentitySubject::new("90000001").unwrap(),
        )
        .await
        .unwrap()
        .expect("§7: Jack's link survives");
    assert_eq!(
        (jack.account, jack.provider),
        (AccountId::new(15), ProviderId::new(1))
    );
    assert_eq!(
        (
            jack.email_snapshot.as_deref(),
            jack.display_name_snapshot.as_deref()
        ),
        (
            Some("jack.linked@example.org"),
            Some("Jack Linked (GitHub)")
        )
    );
    assert!(jack.last_login_at.is_some());

    let created_through_mail = "after_mail_confirmation".to_owned();
    assert_eq!(
        provider_rows(&db).await,
        vec![
            (
                1,
                "github".to_owned(),
                "Iv1.seedfixture0000001".to_owned(),
                true,
                created_through_mail.clone(),
                None,
                None
            ),
            (
                2,
                "generic_oauth2".to_owned(),
                "seed-oauth-client".to_owned(),
                false,
                created_through_mail,
                Some("sub".to_owned()),
                Some("email".to_owned())
            ),
        ]
    );
    assert!(!has_table(&db, STAGED).await, "the run sealed them");
    assert_eq!(
        opened_secrets(&db, &secret_keys()).await,
        vec![
            (
                1,
                Some("seed-fixture-github-client-secret-not-real".to_owned())
            ),
            (
                2,
                Some("seed-fixture-oauth-client-secret-not-real".to_owned())
            ),
        ]
    );
    // §7: the expired login flow is dropped, never completable.
    assert!(!has_table(&db, "external_auth_login_flows").await);
}

/// The external sign-in operator scope is gone: the operator holding it keeps every other scope.
#[tokio::test]
async fn the_external_auth_operator_scope_is_removed_and_the_others_kept() {
    let database = external_database("ygg_adoption_external_scope").await;
    let db = &database.db;
    db.execute_raw(Statement::from_string(
        db.get_database_backend(),
        "INSERT INTO user_operator_scopes (user_id, scope, created_at) VALUES \
         (6, 'com.astercosm.yggdrasil.permission.admin.external_auth', '2026-12-01 00:00:00')",
    ))
    .await
    .unwrap();

    migrate(db).await.unwrap();

    let scopes: Vec<String> = db
        .query_all_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT scope FROM user_operator_scopes WHERE user_id = 6 ORDER BY scope",
        ))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect();
    assert_eq!(scopes, ["com.astercosm.yggdrasil.permission.admin.audit"]);
    database.cleanup().await;
}
