use std::collections::BTreeMap;
use std::sync::Arc;

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseConnection, StatementBuilder};

use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::AccountStatus;
use aster_forge_auth::accounts::test_support;
use aster_forge_auth::accounts::{Account, AccountStore, Created, NewAccount};
use aster_forge_auth::credentials::{
    CredentialVerifier, DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY, LoginBackoff, PasswordHashRuntime,
};
use aster_forge_auth::sessions::{BearerIssue, BearerSessions, SessionTokens, Sessions};
use aster_forge_auth::sign_in::{
    FirstFactor, NoSecondFactors, PasskeyVerification, SecondFactorInput, SignInLock,
};
use aster_forge_auth::tokens::{JwtDomain, JwtKey, JwtLeeway, JwtVerifier, TokenLifetime};
use aster_forge_db::DbError;
use aster_forge_db::schema::{ForgeReady, ForgeStore as _};
use aster_forge_db::transaction::with_transaction;
use aster_forge_db_migration::testing::ProductMigrationStop;
use aster_forge_test::database::TestDatabase;
use aster_forge_utils::time::{SystemClock, TimeSource};
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::identity::username::UsernamePolicy;

use crate::Migrator;
use crate::secrets::{CLIENT_TOKEN, STAGED, YGGDRASIL_SESSION_EXTRAS};
use crate::test_support::{migrate_until, secret_keys, system_clock, test_database};

/// This migration, by name.
const MIGRATION: &str = "m20261220_000001_seal_client_tokens";

/// The length of the longest token the pre-sealing column could hold: its envelope is the
/// widest value the widened column must take.
const LONG_TOKEN_LEN: usize = 255;

/// A fixture step that a fixed test input must not make fail.
struct FixtureError(String);

impl std::fmt::Display for FixtureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<DbError> for FixtureError {
    fn from(error: DbError) -> Self {
        Self(error.to_string())
    }
}

/// The upgrade, with one beta.3-shaped extras row per `token`: returns the database and the
/// `(sid, plaintext token)` pairs the rows were written with.
async fn upgrade(
    prefix: &str,
    tokens: &[&str],
) -> (TestDatabase, DatabaseConnection, Vec<(String, String)>) {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    let ready = migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    let mut sessions = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let sid = insert_extras(&db, &ready, index, token).await;
        sessions.push((sid, (*token).to_owned()));
    }
    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    (database, db, sessions)
}

/// A beta.3-shaped extras row for one real account with one live bearer session, minted
/// through Forge's public APIs (`accounts::test_support` and the sign-in stage): the extras
/// row's foreign key needs a real session, and a product test must not hold Forge's internal
/// column contracts. Returns the `sid` the row was written under. The sessions-side mint
/// helper this wants is AsterForge#920.
async fn insert_extras(
    db: &DatabaseConnection,
    ready: &ForgeReady,
    index: usize,
    client_token: &str,
) -> String {
    let accounts = AccountStore::connect(ready, ()).expect("the account store should connect");
    let sessions = Sessions::connect(ready, session_tokens())
        .await
        .expect("the session store should connect");
    let no_second_factors = NoSecondFactors::connect(ready)
        .await
        .expect("the sign-in step should connect");
    let hasher = PasswordHashRuntime::new(DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY);
    let credentials = CredentialVerifier::new(
        hasher,
        LoginBackoff::disabled(),
        UsernamePolicy::ASCII_4_TO_16,
    )
    .await
    .expect("the password verifier should start");
    let password = credentials
        .hash_new_password("test-account-password-1")
        .await
        .expect("the test password should hash");
    let username = UsernamePolicy::ASCII_4_TO_16
        .parse(&format!("tester{index}"))
        .expect("the test username follows the policy");
    let email = NormalizedEmail::parse(&format!("tester{index}@example.org"))
        .expect("the test address parses");

    let account = with_transaction(&AuthConnection::new(db), async |auth| {
        let created = test_support::create_account(
            &accounts,
            auth,
            NewAccount {
                username: &username,
                email: &email,
                password: &password,
                must_change_password: false,
                status: AccountStatus::Active,
            },
        )
        .await
        .map_err(|error| FixtureError(error.to_string()))?;
        match created {
            Created::Held(created) => Ok(Account::clone(created.account())),
            Created::UsernameTaken
            | Created::EmailTaken(_)
            | Created::SignInAgain
            | Created::Refused => Err(FixtureError(
                "the fixture account's name is free".to_owned(),
            )),
        }
    })
    .await
    .unwrap_or_else(|error: FixtureError| panic!("minting the fixture account: {error}"));

    let sid = with_transaction(&AuthConnection::new(db), async |auth| {
        let pending = match accounts
            .lock_first_factor(
                auth,
                &FirstFactor::passkey(&account, PasskeyVerification::UserVerified),
            )
            .await
            .map_err(|error| FixtureError(error.to_string()))?
        {
            SignInLock::Pending(pending) => pending,
            SignInLock::Refused | SignInLock::AccessReviewInProgress => {
                return Err(FixtureError(
                    "the fixture account should sign in".to_owned(),
                ));
            }
        };
        let signed_in = no_second_factors
            .sign_in(pending, SecondFactorInput::None)
            .await
            .map_err(|error| FixtureError(error.to_string()))?
            .expect("the fixture account signs in without second factors");
        let lifetime =
            TokenLifetime::try_from(3_600_u64).expect("the fixture lifetime is in bounds");
        match sessions
            .issue_bearer_in(signed_in, lifetime, BearerSessions::new::<10>())
            .await
            .map_err(|error| FixtureError(error.to_string()))?
        {
            BearerIssue::Issued(_held, issued) => Ok(issued.session().as_str().to_owned()),
            BearerIssue::Restricted(..) => Err(FixtureError(
                "the fixture account is unrestricted".to_owned(),
            )),
        }
    })
    .await
    .unwrap_or_else(|error: FixtureError| panic!("minting the fixture session: {error}"));

    let extras = Query::insert()
        .into_table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
        .columns([Alias::new("session_id"), Alias::new(CLIENT_TOKEN)])
        .values_panic([sid.clone().into(), client_token.into()])
        .to_owned();
    db.execute(&extras).await.unwrap();
    sid
}

/// The session tokens of a store: any valid key and domain, as the adoption tests use.
fn session_tokens() -> SessionTokens {
    let time_source: Arc<dyn TimeSource> = Arc::new(SystemClock);
    SessionTokens::new(JwtVerifier::new(
        JwtKey::hmac([7_u8; 32]).expect("the fixture HMAC key is valid"),
        JwtDomain::new("aster-yggdrasil", "aster-yggdrasil-panel")
            .expect("the fixture token domain is valid"),
        JwtLeeway::secs::<0>(),
        time_source,
    ))
    .expect("the fixture token verifier assembles")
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
    let (database, db, sessions) = upgrade(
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
    for (sid, plaintext) in &sessions {
        let envelope = sealed.get(sid).expect("the session's extras row is stored");
        assert!(!envelope.contains(plaintext), "plaintext is stored");
        assert_eq!(opened(sid, envelope), *plaintext);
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
    let (database, db, sessions) = upgrade("ygg_seal_client_tokens_empty", &[]).await;
    assert!(sessions.is_empty());
    assert!(!has_staged(&db).await, "nothing to seal");
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert!(stored(&db).await.is_empty());
    db.close().await.unwrap();
    database.cleanup().await;
}
