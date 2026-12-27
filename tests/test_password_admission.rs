//! Passwords through Forge's credential verifier and its admission (AsterForge #806), on the
//! product's two password sign-ins: the panel's `POST /api/v1/auth/login` and the launcher's
//! `authenticate`. Run on SQLite by default and on PostgreSQL and MySQL with
//! `ASTER_TEST_DATABASE_BACKEND`.
//!
//! - Passwords stored before the adoption keep signing in whatever their characters or length (the
//!   rules for new passwords never apply to a sign-in), and an admitted sign-in replaces an
//!   outdated hash with one of the current work factor, of the same password.
//! - An unknown name and a wrong password take the same path: one password hash each, the same
//!   answer.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

#[macro_use]
mod common;

use std::rc::Rc;

use actix_web::test;
use aster_forge_crypto::{
    PasswordHashPolicy, PasswordHashVerification, PasswordHashVerificationLimits,
    PasswordHashWorkFactor, hash_password, verify_password,
};
use aster_forge_db::testing::interleave::Scenario;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil_model::types::user::UserRole;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait as _};
use serde_json::{Value, json};

/// Forge's account table and its hash column.
const ACCOUNTS: &str = "aster_forge_auth_accounts";
const PASSWORD_HASH: &str = "password_hash";

/// Forge's pause point right after a password hash job takes its permit: one hit per hash.
const PERMIT_ACQUIRED: &str = "password_hash.permit_acquired";

/// A password with characters outside ASCII, which the rules for new passwords refuse.
const NON_ASCII_PASSWORD: &str = "pässwörd-密码好";

/// A password of 128 bytes, the longest the pre-adoption rules took.
fn long_password() -> String {
    let password = "L0ng-pass".repeat(15)[..128].to_owned();
    assert_eq!(password.len(), 128);
    password
}

/// The work factor of the `argon2` crate's defaults, which the pre-adoption releases hashed with:
/// 19 MiB, below the runtime policy's 64 MiB.
fn outdated_policy() -> PasswordHashPolicy {
    PasswordHashPolicy::new(
        PasswordHashWorkFactor::new(19_456, 2, 1, 32).expect("the legacy work factor is valid"),
        PasswordHashVerificationLimits::default(),
    )
    .expect("the legacy policy is within the verification limits")
}

/// An account whose stored hash is an outdated one of `password`, as the account import left
/// a pre-adoption account.
async fn legacy_account(state: &AppState, username: &str, email: &str, password: &str) -> i64 {
    let account = common::accounts::create_account(state, username, email, UserRole::User).await;
    let id = account.account_id().get();
    let hash = hash_password(password, &outdated_policy()).expect("the legacy hash builds");
    store_hash(state, id, &hash).await;
    assert_eq!(stored_hash(state, id).await, hash);
    id
}

async fn store_hash(state: &AppState, id: i64, hash: &str) {
    // The fixture writes a legacy hash behind the verifier's back, on purpose.
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its primary key in a test fixture, behind the verifier's back (AsterForge #543)"
    )]
    let update = Query::update()
        .table(Alias::new(ACCOUNTS))
        .value(Alias::new(PASSWORD_HASH), hash)
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .to_owned();
    state
        .writer_db()
        .execute(&update)
        .await
        .expect("the legacy hash should store");
}

async fn stored_hash(state: &AppState, id: i64) -> String {
    let select = Query::select()
        .column(Alias::new(PASSWORD_HASH))
        .from(Alias::new(ACCOUNTS))
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .to_owned();
    state
        .writer_db()
        .query_one(&select)
        .await
        .expect("the hash should read")
        .expect("the account exists")
        .try_get("", PASSWORD_HASH)
        .expect("the hash is text")
}

/// The stored hash after an admitted sign-in: another string, of the runtime's work factor (no
/// further rehash due), and it still verifies `password`.
async fn assert_upgraded(state: &AppState, id: i64, password: &str, before: &str) {
    let after = stored_hash(state, id).await;
    assert_ne!(after, before, "the outdated hash is replaced");
    assert_eq!(
        verify_password(password, &after, &PasswordHashPolicy::default())
            .expect("the new hash verifies"),
        PasswordHashVerification::Match,
        "the new hash is of the same password, at the runtime's work factor"
    );
    assert_eq!(
        verify_password(password, before, &PasswordHashPolicy::default())
            .expect("the old hash verifies"),
        PasswordHashVerification::MatchNeedsRehash,
        "the fixture's hash was outdated"
    );
}

async fn panel_login<S, B>(app: &S, identifier: &str, password: &str) -> (u16, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({ "identifier": identifier, "password": password }))
        .to_request();
    let resp = test::call_service(app, req).await;
    let status = resp.status().as_u16();
    (status, test::read_body_json(resp).await)
}

async fn launcher_authenticate<S, B>(app: &S, email: &str, password: &str) -> (u16, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .set_json(json!({
            "username": email,
            "password": password,
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(app, req).await;
    let status = resp.status().as_u16();
    (status, test::read_body_json(resp).await)
}

#[actix_web::test]
async fn a_legacy_password_signs_in_to_the_panel_and_its_hash_is_upgraded() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let long = long_password();
    for (n, password) in [NON_ASCII_PASSWORD, long.as_str()].into_iter().enumerate() {
        let username = format!("legacy-panel-{n}");
        let id = legacy_account(
            &state,
            &username,
            &format!("legacy-panel-{n}@example.com"),
            password,
        )
        .await;
        let before = stored_hash(&state, id).await;

        let (status, body) = panel_login(&app, &username, password).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["data"]["status"], "authenticated");
        assert_upgraded(&state, id, password, &before).await;

        // The upgraded hash signs in again.
        let (status, body) = panel_login(&app, &username, password).await;
        assert_eq!(status, 200, "{body}");
    }
}

#[actix_web::test]
async fn a_legacy_password_authenticates_a_launcher_and_its_hash_is_upgraded() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let long = long_password();
    for (n, password) in [NON_ASCII_PASSWORD, long.as_str()].into_iter().enumerate() {
        let email = format!("legacy-launcher-{n}@example.com");
        let id = legacy_account(&state, &format!("legacy-ygg-{n}"), &email, password).await;
        let before = stored_hash(&state, id).await;

        let (status, body) = launcher_authenticate(&app, &email, password).await;
        assert_eq!(status, 200, "{body}");
        assert!(body["accessToken"].is_string(), "{body}");
        assert_upgraded(&state, id, password, &before).await;

        let (status, body) = launcher_authenticate(&app, &email, password).await;
        assert_eq!(status, 200, "{body}");
    }
}

/// An unknown name and a known name with a wrong password run one password hash each (Forge
/// hashes a dummy for the unknown one) and get the same answer; the right password runs one too.
/// The hashes are counted at Forge's hash permit, not timed.
#[actix_web::test]
async fn an_unknown_name_and_a_wrong_password_take_the_same_path() {
    let state = common::setup().await;
    let app = Rc::new(create_test_app!(state.clone()));
    common::accounts::create_account(&state, "alex", "alex@example.com", UserRole::User).await;

    let scenario = Scenario::new();
    let permit = scenario.arm(PERMIT_ACQUIRED).expect("the point arms");
    permit.pass(usize::MAX);
    let attempt = async |identifier: &'static str, password: &'static str| {
        let before = permit.hits();
        let app = Rc::clone(&app);
        let answer = scenario
            .spawn_local("login", async move {
                panel_login(&*app, identifier, password).await
            })
            .join()
            .await
            .expect("the sign-in runs");
        (answer, permit.hits() - before)
    };

    let ((unknown_status, unknown), unknown_hashes) =
        attempt("nobody-here", "wrong-password-1").await;
    let ((wrong_status, wrong), wrong_hashes) = attempt("alex", "wrong-password-1").await;
    assert_eq!(unknown_status, 401, "{unknown}");
    assert_eq!(wrong_status, unknown_status);
    assert_eq!(unknown["code"], "auth.credentials_failed");
    assert_eq!(wrong["code"], unknown["code"]);
    assert_eq!(unknown_hashes, 1, "the unknown name hashes once");
    assert_eq!(wrong_hashes, unknown_hashes, "the same path");

    let ((right_status, right), right_hashes) =
        attempt("alex", common::accounts::TEST_ACCOUNT_PASSWORD).await;
    assert_eq!(right_status, 200, "{right}");
    assert_eq!(right_hashes, 1, "a current hash is verified and kept");
}
