//! The external sign-in on Forge's flows, through its routes: the start's browser cookie, the
//! callback, the mail step and the link page. Nothing links by address.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use aster_forge_mail::testing::MemoryMailSender;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::api::api_error_code::ApiErrorCode;
use aster_yggdrasil::db::repository::external_auth_provider_repo;
use aster_yggdrasil::types::external_auth::{
    ExternalAuthAccountCreation, ExternalAuthProviderKind, StoredExternalAuthProviderOptions,
};
use chrono::TimeDelta;
use sea_orm::{ActiveValue::Set, IntoActiveModel};
use serde_json::Value;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::{
    TestOidcProviderOptions, configure_oidc_public_site_url,
    create_external_auth_provider_with_key, start_login, start_mock_external_auth_provider,
};

const RETURN_PATH: &str = "/app/account/wardrobe";

/// A manual clock starting at the current system time.
fn manual_clock() -> ManualClock {
    ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    )
}

#[actix_web::test]
async fn callback_without_the_starting_browser_cookie_is_refused() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, None).await;

    flow::assert_error_redirect(&resp);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_vouched_address_creates_the_account_and_signs_in_again_by_subject() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let (location, _) = flow::assert_signed_in_redirect(&resp);
    assert!(
        location.contains("/app/force-password-change"),
        "a created account must set its first password: {location}"
    );

    // The same callback again is a replay: refused.
    let replay = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    flow::assert_error_redirect(&replay);

    let again = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &again.state, Some(&again.browser_cookie)).await;
    flow::assert_signed_in_redirect(&resp);
    server.stop(true).await;
}

#[actix_web::test]
async fn the_first_password_clears_the_restriction_and_starts_from_a_recent_sign_in() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let (location, access) = flow::assert_signed_in_redirect(&resp);
    assert!(
        location.contains("/app/force-password-change"),
        "{location}"
    );
    let me = flow::current_user(&app, &access).await;
    assert_eq!(me["must_change_password"], true);
    assert_eq!(me["has_password"], false);
    assert_eq!(me["email_standing"], "proven");
    // The restricted session reaches only what a password change may use until it sets one.
    let refused = common::request::answer(
        &app,
        common::request::get()
            .uri("/api/v1/auth/external-auth/links")
            .insert_header(("Cookie", common::access_cookie_header(&access)))
            .to_request(),
    )
    .await;
    assert_eq!(refused.0, 403);
    assert_eq!(refused.1["code"], "auth.password_change_required");

    let set = flow::set_first_password(&app, &access, "first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let new_access = common::extract_cookie(&set, "ygg-access").expect("a new session");
    let me = flow::current_user(&app, &new_access).await;
    assert_eq!(me["must_change_password"], false);
    assert_eq!(me["has_password"], true);
    // The account has a password now: a request without the current one is refused.
    let repeated = flow::set_first_password(&app, &new_access, "again-zvpueqes").await;
    assert_eq!(repeated.status(), 400);
    let body: Value = test::read_body_json(repeated).await;
    assert_eq!(body["code"], "auth.current_password_required");
    // The full session reaches the routes a restricted one may not.
    assert_eq!(flow::links(&app, &new_access).await.len(), 1);

    // Password sign-in now works; the provider still signs in, unrestricted, too.
    let login = common::request::answer(
        &app,
        common::request::post()
            .uri("/api/v1/auth/login")
            .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
            .set_json(serde_json::json!({
                "identifier": "oidc-user@example.com",
                "password": "first-zvpueqes",
            }))
            .to_request(),
    )
    .await;
    assert_eq!(login.0, 200, "{}", login.1);
    let again = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &again.state, Some(&again.browser_cookie)).await;
    let (location, _) = flow::assert_signed_in_redirect(&resp);
    assert!(location.contains(RETURN_PATH), "{location}");
    server.stop(true).await;
}

#[actix_web::test]
async fn a_waived_first_password_keeps_the_created_account_unrestricted() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;
    flow::set_external_first_password_required(&state, false);

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let (location, access) = flow::assert_signed_in_redirect(&resp);
    assert!(location.contains(RETURN_PATH), "{location}");
    let me = flow::current_user(&app, &access).await;
    assert_eq!(me["must_change_password"], false);
    assert_eq!(me["has_password"], false);
    assert_eq!(flow::links(&app, &access).await.len(), 1);

    // Without a password the first one is set from the live session, still recent; the password
    // then signs in.
    let set = flow::set_first_password(&app, &access, "later-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let login = common::request::answer(
        &app,
        common::request::post()
            .uri("/api/v1/auth/login")
            .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
            .set_json(serde_json::json!({
                "identifier": "oidc-user@example.com",
                "password": "later-zvpueqes",
            }))
            .to_request(),
    )
    .await;
    assert_eq!(login.0, 200, "{}", login.1);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_stale_first_password_change_answers_sign_in_again() {
    let clock = manual_clock();
    let mailbox = MemoryMailSender::default();
    let state = common::setup_with_clock(&clock, mailbox.sender()).await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;
    flow::set_external_first_password_required(&state, false);

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let (_, access) = flow::assert_signed_in_redirect(&resp);
    let base = state
        .clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the manual clock reads");
    clock.advance(TimeDelta::seconds(601));

    let stale = flow::set_first_password(&app, &access, "stale-zvpueqes").await;
    assert_eq!(stale.status(), 401);
    let body: Value = test::read_body_json(stale).await;
    assert_eq!(body["code"], "auth.sign_in_again");

    // Still inside the recent window: the clock back near the sign-in, the session counts as
    // recent (the access token's own lifetime is long; its sign-in time is what counts).
    clock.set(base);
    let set = flow::set_first_password(&app, &access, "fresh-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let login = common::request::answer(
        &app,
        common::request::post()
            .uri("/api/v1/auth/login")
            .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
            .set_json(serde_json::json!({
                "identifier": "oidc-user@example.com",
                "password": "fresh-zvpueqes",
            }))
            .to_request(),
    )
    .await;
    assert_eq!(login.0, 200, "{}", login.1);
    server.stop(true).await;
}

/// A passwordless account whose session signed in past the recent window cannot set a first
/// password: Forge asks for a recent sign-in (`Recency::Recent`), so the answer is 401
/// `auth.sign_in_again`, and another provider sign-in restores it.
#[actix_web::test]
async fn a_passwordless_account_past_the_recent_window_cannot_set_a_first_password() {
    let clock = manual_clock();
    let mailbox = MemoryMailSender::default();
    let state = common::setup_with_clock(&clock, mailbox.sender()).await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;
    flow::set_external_first_password_required(&state, false);

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let (_, access) = flow::assert_signed_in_redirect(&resp);
    let base = state
        .clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the manual clock reads");
    clock.advance(TimeDelta::seconds(601));

    let stale = flow::set_first_password(&app, &access, "stale-zkqzo-bhr").await;
    assert_eq!(stale.status(), 401);
    let body: Value = test::read_body_json(stale).await;
    assert_eq!(body["code"], "auth.sign_in_again");
    let me = flow::current_user(&app, &access).await;
    assert_eq!(me["has_password"], false, "nothing was written");
    assert_eq!(me["must_change_password"], false);

    // A fresh provider sign-in gives a new, recent session that can set the first password.
    // Forge's token verifier reads the process's system clock (`SystemClock`), not the test's
    // manual one: a token minted at the moved time is not yet valid. The test's clock comes back
    // first, so the fresh sign-in is stamped, and judged, at the original instant.
    clock.set(base);
    let again = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &again.state, Some(&again.browser_cookie)).await;
    let (_, fresh) = flow::assert_signed_in_redirect(&resp);
    let set = flow::set_first_password(&app, &fresh, "fresh-zkqzo-bhr").await;
    let status = set.status();
    let body: Value = test::read_body_json(set).await;
    assert_eq!(status, 200, "{body}");
    server.stop(true).await;
}

#[actix_web::test]
async fn a_state_without_a_live_flow_goes_back_to_the_login_page_and_consumes_nothing() {
    let clock = manual_clock();
    let mailbox = MemoryMailSender::default();
    let state = common::setup_with_clock(&clock, mailbox.sender()).await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;
    let start_again = Some(ApiErrorCode::ExternalAuthStateExpired.as_str());

    // Unknown: a state no flow has, from a browser with a live sign-in, which it leaves alone.
    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let unknown = flow::finish_callback(&app, "no-such-state", Some(&sign_in.browser_cookie)).await;
    assert_eq!(
        flow::assert_error_redirect(&unknown).as_deref(),
        start_again
    );
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    flow::assert_signed_in_redirect(&resp);

    // Consumed: the same callback again.
    let replay = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    assert_eq!(flow::assert_error_redirect(&replay).as_deref(), start_again);

    // Expired: past the flow's ten minutes (last, as the mock's tokens keep the real time).
    let late = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    clock.advance(TimeDelta::seconds(601));
    let resp = flow::finish_callback(&app, &late.state, Some(&late.browser_cookie)).await;
    assert_eq!(flow::assert_error_redirect(&resp).as_deref(), start_again);
    server.stop(true).await;
}

#[actix_web::test]
async fn the_mail_step_confirms_only_in_the_starting_browser() {
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.clear_email();
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let pending = flow::mail_step_pending(&resp);

    // Another browser can neither ask for the mail nor confirm it.
    let other = flow::request_mail_step(&app, "", &pending, "new-player@example.com").await;
    assert_eq!(other.status(), 400);
    assert_eq!(flow::error_code(other).await, "external_auth.state_expired");

    let resp = flow::request_mail_step(
        &app,
        &sign_in.browser_cookie,
        &pending,
        "new-player@example.com",
    )
    .await;
    assert_eq!(resp.status(), 200);
    let (mailed_pending, token) = flow::mailed_mail_step_link(&state, &mailbox)
        .await
        .expect("the mail step's link is mailed");
    assert_eq!(mailed_pending, pending);

    let elsewhere = flow::confirm_mail_step(&app, None, &pending, &token).await;
    assert_eq!(elsewhere.status(), 200);
    assert!(common::extract_cookie(&elsewhere, "ygg-access").is_none());
    let body: Value = test::read_body_json(elsewhere).await;
    assert_eq!(body["data"]["status"], "paste_in_starting_window");

    let resp = flow::confirm_mail_step(&app, Some(&sign_in.browser_cookie), &pending, &token).await;
    assert_eq!(resp.status(), 200);
    assert!(common::extract_cookie(&resp, "ygg-access").is_some());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["status"], "password_change_required");
    assert_eq!(body["data"]["return_path"], RETURN_PATH);
    assert!(body["data"]["expires_in"].as_u64().is_some());
    server.stop(true).await;
}

#[actix_web::test]
async fn a_taken_address_is_linked_only_by_its_signed_in_owner() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    // The account that has the provider's address.
    let (owner, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.set_email("test@example.com");
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &owner, options).await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    // No session by address: the owner signs in and links.
    let pending = flow::link_page_pending(&resp);

    let described = flow::describe_link(&app, &owner, &sign_in.browser_cookie, &pending).await;
    assert_eq!(described.status(), 200);
    let body: Value = test::read_body_json(described).await;
    assert_eq!(body["data"]["provider_kind"], "oidc");

    let linked = flow::complete_link(&app, &owner, &sign_in.browser_cookie, &pending).await;
    assert_eq!(linked.status(), 200);
    let body: Value = test::read_body_json(linked).await;
    assert_eq!(body["data"]["status"], "linked");

    // Linked: the next sign-in through the provider signs the owner in.
    let again = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &again.state, Some(&again.browser_cookie)).await;
    flow::assert_signed_in_redirect(&resp);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_declined_sign_in_cannot_be_linked() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (owner, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.set_email("test@example.com");
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &owner, options).await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let pending = flow::link_page_pending(&resp);

    let declined = flow::decline_link(&app, &sign_in.browser_cookie, &pending).await;
    assert_eq!(declined.status(), 200);

    let linked = flow::complete_link(&app, &owner, &sign_in.browser_cookie, &pending).await;
    assert_eq!(linked.status(), 400);
    assert_eq!(
        flow::error_code(linked).await,
        "external_auth.state_expired"
    );
    server.stop(true).await;
}

/// Stores `options` as the provider's options, bypassing the admin API's checks, as a row
/// written before the options were checked could be.
async fn store_raw_options(
    state: &aster_yggdrasil::runtime::AppState,
    key: &str,
    options: &str,
) -> i64 {
    let provider = external_auth_provider_repo::find_by_kind_key(
        state.writer_db(),
        ExternalAuthProviderKind::Oidc,
        key,
    )
    .await
    .expect("the provider lookup should succeed")
    .expect("the provider should exist");
    let id = provider.id;
    let mut active = provider.into_active_model();
    active.options = Set(StoredExternalAuthProviderOptions(options.to_string()));
    external_auth_provider_repo::update(state.writer_db(), active)
        .await
        .expect("the raw options should store");
    id
}

/// Starts a sign-in through the route and answers the response, whatever its status.
async fn start_sign_in_response<S, B, E>(app: &S, key: &str) -> actix_web::dev::ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: actix_web::body::MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::post()
        .uri(&format!("/api/v1/auth/external-auth/oidc/{key}/start"))
        .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({ "return_path": RETURN_PATH }))
        .to_request();
    test::call_service(app, req).await
}

/// The admin listing's entry for `provider_id`.
async fn admin_listed_provider<S, B, E>(app: &S, admin_token: &str, provider_id: i64) -> Value
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: actix_web::body::MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "the listing answers despite a broken row"
    );
    let body: Value = test::read_body_json(resp).await;
    body["data"]["items"]
        .as_array()
        .expect("the listing answers items")
        .iter()
        .find(|item| item["id"] == provider_id)
        .cloned()
        .expect("the provider is listed")
}

#[actix_web::test]
async fn corrupt_stored_options_refuse_sign_in_until_an_administrator_saves_them() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;
    let provider_id = store_raw_options(&state, &key, r#"{"microsoft":"#).await;

    let refused = start_sign_in_response(&app, &key).await;
    assert_eq!(refused.status(), 500);
    assert!(
        flow::sign_in_cookie(&refused).is_none(),
        "a refused start sets no sign-in cookie"
    );
    assert_eq!(
        flow::error_code(refused).await,
        "external_auth.provider_misconfigured"
    );

    let listed = admin_listed_provider(&app, &admin, provider_id).await;
    assert_eq!(listed["options_unreadable"], true);
    assert_eq!(listed["options"], serde_json::json!({}));

    flow::update_provider(
        &app,
        &admin,
        provider_id,
        serde_json::json!({ "options": {} }),
    )
    .await;
    let listed = admin_listed_provider(&app, &admin, provider_id).await;
    assert_eq!(listed["options_unreadable"], false);
    flow::start_sign_in(&app, "oidc", &key, RETURN_PATH).await;

    server.stop(true).await;
}

#[actix_web::test]
async fn an_options_payload_that_is_not_an_options_document_is_refused_at_write() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;
    let provider = external_auth_provider_repo::find_by_kind_key(
        state.writer_db(),
        ExternalAuthProviderKind::Oidc,
        &key,
    )
    .await
    .expect("the provider lookup should succeed")
    .expect("the provider should exist");

    for options in [
        serde_json::json!("not an object"),
        serde_json::json!({ "microsoft": 5 }),
        serde_json::json!({ "microsoft": { "tenant": "organizations" } }),
    ] {
        let req = crate::common::request::patch()
            .uri(&format!(
                "/api/v1/admin/external-auth/providers/{}",
                provider.id
            ))
            .insert_header(("Cookie", common::access_cookie_header(&admin)))
            .insert_header(common::csrf_header_for(&admin))
            .set_json(serde_json::json!({ "options": options }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "{options}");
    }
    let stored = external_auth_provider_repo::find_by_id(state.writer_db(), provider.id)
        .await
        .expect("the provider should still exist");
    assert_eq!(
        stored.options, provider.options,
        "a refused write changes nothing"
    );

    server.stop(true).await;
}

/// Every external step a page starts must come from a page of this site: another site's request,
/// and one that names no source, are refused before anything is read, and the start sets no
/// sign-in cookie.
#[actix_web::test]
async fn the_page_steps_are_refused_from_elsewhere_or_without_a_source() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;

    let pending = "a".repeat(43);
    let steps = [
        (
            format!("/api/v1/auth/external-auth/oidc/{key}/start"),
            serde_json::json!({ "return_path": RETURN_PATH }),
        ),
        (
            "/api/v1/auth/external-auth/email-verification/start".to_owned(),
            serde_json::json!({ "pending": pending, "email": "someone@example.com" }),
        ),
        (
            "/api/v1/auth/external-auth/email-verification/confirm".to_owned(),
            serde_json::json!({ "pending": pending, "token": "token" }),
        ),
        (
            "/api/v1/auth/external-auth/link/decline".to_owned(),
            serde_json::json!({ "pending": pending }),
        ),
    ];
    for (uri, body) in &steps {
        for origin in [Some("https://elsewhere.example"), None] {
            let mut req = crate::common::request::post().uri(uri).set_json(body);
            if let Some(origin) = origin {
                req = req.insert_header(("Origin", origin));
            }
            let resp = test::call_service(&app, req.to_request()).await;
            assert_eq!(resp.status(), 403, "{uri} from {origin:?}");
            assert!(
                flow::sign_in_cookie(&resp).is_none(),
                "{uri} from {origin:?} sets no sign-in cookie"
            );
            assert_eq!(
                flow::error_code(resp).await,
                "auth.request_source_untrusted",
                "{uri} from {origin:?}"
            );
        }
    }
    server.stop(true).await;
}

#[actix_web::test]
async fn a_too_long_return_path_is_refused_with_its_code() {
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);

    let long = format!("/{}", "a".repeat(2048));
    let req = crate::common::request::post()
        .uri("/api/v1/auth/external-auth/oidc/missing/start")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .set_json(serde_json::json!({ "return_path": long }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "external_auth.return_path_invalid");
}
