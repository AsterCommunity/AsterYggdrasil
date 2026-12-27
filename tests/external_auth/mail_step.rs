//! The mail step on Forge's flows: a sign-in without a vouched address proves one by mail, and
//! what the confirmed address then decides (a new account, the owner links, a refusal).
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use aster_forge_mail::testing::MemoryMailSender;
use aster_yggdrasil::api::api_error_code::ApiErrorCode;
use aster_yggdrasil::runtime::AppState;
use serde_json::Value;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::mock::MockOidcProvider;
use crate::external_auth::oidc::{
    TestOidcProviderOptions, configure_oidc_public_site_url,
    create_external_auth_provider_with_key, start_login, start_mock_external_auth_provider,
};

const RETURN_PATH: &str = "/app/account/wardrobe";

/// A started sign-in parked at the mail step: its pending id and the starting browser's cookie.
struct AtMailStep {
    pending: String,
    browser_cookie: String,
}

/// Signs in through `key` with a provider that reports no address, up to the mail step.
async fn to_mail_step<S, B, E>(app: &S, mock: &MockOidcProvider, key: &str) -> AtMailStep
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: actix_web::body::MessageBody,
    E: std::fmt::Debug,
{
    let returning = start_login(app, mock, "oidc", key, RETURN_PATH).await;
    let resp = flow::finish_callback(app, &returning.state, Some(&returning.browser_cookie)).await;
    AtMailStep {
        pending: flow::mail_step_pending(&resp),
        browser_cookie: returning.browser_cookie,
    }
}

/// Asks for the mail of `email` and answers the mailed pending id and token.
async fn mailed<S, B, E>(
    app: &S,
    state: &AppState,
    mailbox: &MemoryMailSender,
    at: &AtMailStep,
    email: &str,
) -> String
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: actix_web::body::MessageBody,
    E: std::fmt::Debug,
{
    let resp = flow::request_mail_step(app, &at.browser_cookie, &at.pending, email).await;
    assert_eq!(resp.status(), 200);
    let (pending, token) = flow::mailed_mail_step_link(state, mailbox)
        .await
        .expect("the mail step's link is mailed");
    assert_eq!(pending, at.pending);
    token
}

async fn status_of<B: actix_web::body::MessageBody>(
    resp: actix_web::dev::ServiceResponse<B>,
) -> Value {
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    body["data"]["status"].clone()
}

#[actix_web::test]
async fn a_new_address_creates_the_account_after_confirmation() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.clear_email();
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;

    let at = to_mail_step(&app, &mock, &key).await;
    let token = mailed(&app, &state, &mailbox, &at, "new-player@example.com").await;
    let resp = flow::confirm_mail_step(&app, Some(&at.browser_cookie), &at.pending, &token).await;
    let access = common::extract_cookie(&resp, "ygg-access").expect("signed in");
    assert_eq!(status_of(resp).await, "password_change_required");
    let account = flow::current_user(&app, &access).await;
    assert_eq!(account["email"], "new-player@example.com");
    assert_eq!(account["must_change_password"], true);
    assert_eq!(account["has_password"], false);
    let set = flow::set_first_password(&app, &access, "mail-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let access = common::extract_cookie(&set, "ygg-access").expect("a new session");
    assert_eq!(flow::links(&app, &access).await.len(), 1);

    // The link is used: a second confirmation does nothing.
    let replay = flow::confirm_mail_step(&app, Some(&at.browser_cookie), &at.pending, &token).await;
    assert!(common::extract_cookie(&replay, "ygg-access").is_none());
    server.stop(true).await;
}

#[actix_web::test]
async fn a_confirmed_address_of_an_account_asks_its_owner_to_link() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.clear_email();
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    admin_create_user!(app, admin, "mailowner", "owner@example.com", "password123");
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;

    let at = to_mail_step(&app, &mock, &key).await;
    let token = mailed(&app, &state, &mailbox, &at, "owner@example.com").await;
    let resp = flow::confirm_mail_step(&app, Some(&at.browser_cookie), &at.pending, &token).await;
    assert!(common::extract_cookie(&resp, "ygg-access").is_none());
    assert_eq!(status_of(resp).await, "sign_in_to_link");

    // The owner signs in with the password, then links on the link page.
    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
        .peer_addr(
            "127.0.0.1:12345"
                .parse()
                .expect("the test peer address parses"),
        )
        .set_json(serde_json::json!({ "identifier": "mailowner", "password": "password123" }))
        .to_request();
    let login = test::call_service(&app, req).await;
    assert_eq!(login.status(), 200);
    let owner = common::extract_cookie(&login, "ygg-access").expect("the owner signed in");
    let linked = flow::complete_link(&app, &owner, &at.browser_cookie, &at.pending).await;
    assert_eq!(linked.status(), 200);
    assert_eq!(flow::links(&app, &owner).await.len(), 1);
    server.stop(true).await;
}

#[actix_web::test]
async fn closed_registration_refuses_the_mail_for_a_new_account() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.clear_email();
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;
    let at = to_mail_step(&app, &mock, &key).await;
    flow::set_registration_open(&state, false);

    // The ask refuses while registration is closed, before it writes a flow row or mails a
    // link: the pending sign-in carries no address, so deciding by account existence would
    // make the ask an account-existence oracle.
    let resp = flow::request_mail_step(
        &app,
        &at.browser_cookie,
        &at.pending,
        "new-player@example.com",
    )
    .await;
    assert_eq!(resp.status(), 403);
    assert_eq!(
        flow::error_code(resp).await,
        ApiErrorCode::AuthRegistrationDisabled.as_str()
    );
    assert!(
        mailbox.messages().is_empty(),
        "a closed registration mails nothing"
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn an_entered_address_outside_the_allowed_domains_is_refused() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.clear_email();
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;
    let at = to_mail_step(&app, &mock, &key).await;

    let resp = flow::request_mail_step(&app, &at.browser_cookie, &at.pending, "x@other.test").await;
    assert_eq!(
        flow::error_code(resp).await,
        ApiErrorCode::AuthEmailNotAllowlisted.as_str()
    );
    common::flush_mail_outbox(&state).await;
    assert!(mailbox.messages().is_empty(), "nothing is mailed");

    let resp = flow::request_mail_step(&app, &at.browser_cookie, &at.pending, "not-an-email").await;
    assert_eq!(resp.status(), 400);
    server.stop(true).await;
}

#[actix_web::test]
async fn an_unknown_pending_sign_in_starts_again() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.clear_email();
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;
    let at = to_mail_step(&app, &mock, &key).await;

    let resp = flow::request_mail_step(
        &app,
        &at.browser_cookie,
        "00000000-0000-0000-0000-000000000000",
        "new-player@example.com",
    )
    .await;
    assert_eq!(
        flow::error_code(resp).await,
        ApiErrorCode::ExternalAuthStateExpired.as_str()
    );
    server.stop(true).await;
}
