//! OIDC sign-in on Forge's flows, through the routes: the authorization request, the ID token's
//! checks, what an address decides (vouched, unproven, taken), and accounts that may not sign in.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::{body::MessageBody, dev::ServiceResponse, test};
use aster_yggdrasil::api::api_error_code::ApiErrorCode;
use aster_yggdrasil::services::ops::audit::AuditAction;
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;
use serde_json::Value;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::mock::MockOidcProvider;
use crate::external_auth::oidc::{
    TEST_CLIENT_ID, TestOidcProviderOptions, configure_oidc_public_site_url,
    create_external_auth_provider_with, create_external_auth_provider_with_key,
    created_provider_key, request_mock_authorize, start_login, start_mock_external_auth_provider,
};

#[path = "oidc_removal.rs"]
mod removal;

const RETURN_PATH: &str = "/app/account/wardrobe";
/// The one callback every provider redirects back to.
const CALLBACK_PATH: &str = "/api/v1/auth/external-auth/callback";

/// A provider that creates accounts at once and vouches for `example.com` addresses.
fn vouching(issuer: &str) -> TestOidcProviderOptions {
    let mut options = TestOidcProviderOptions::mock(issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    options
}

/// A whole sign-in through the OIDC provider `key`: start, the provider's authorization, the
/// callback from the starting browser.
async fn sign_in<S, B, E>(app: &S, mock: &MockOidcProvider, key: &str) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let returning = start_login(app, mock, "oidc", key, RETURN_PATH).await;
    flow::finish_callback(app, &returning.state, Some(&returning.browser_cookie)).await
}

#[actix_web::test]
async fn start_needs_the_public_site_url_for_the_callback() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/auth/external-auth/oidc/{key}/start"))
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({ "return_path": RETURN_PATH }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    assert_eq!(
        flow::error_code(resp).await,
        ApiErrorCode::ExternalAuthCallbackRedirectUriRequired.as_str()
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn start_asks_for_a_code_with_pkce_and_a_nonce() {
    let (mock, server) = start_mock_external_auth_provider().await;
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

    let started = flow::start_sign_in(&app, "oidc", &key, RETURN_PATH).await;
    assert!(
        started
            .authorization_url
            .starts_with(&format!("{}/authorize?", mock.issuer))
    );
    request_mock_authorize(&started.authorization_url).await;
    let authorize = mock.last_authorize_request();
    assert_eq!(authorize.response_type, "code");
    assert_eq!(authorize.client_id, TEST_CLIENT_ID);
    assert_eq!(
        authorize.redirect_uri,
        format!("{}{CALLBACK_PATH}", flow::TEST_BROWSER_ORIGIN)
    );
    assert!(
        authorize
            .scope
            .expect("scopes are asked")
            .contains("openid")
    );
    assert_eq!(authorize.code_challenge_method.as_deref(), Some("S256"));
    assert!(
        authorize
            .code_challenge
            .is_some_and(|value| !value.is_empty())
    );
    assert!(!authorize.nonce.is_empty());
    server.stop(true).await;
}

#[actix_web::test]
async fn a_vouched_sign_in_sets_the_session_and_links_the_subject() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

    let resp = sign_in(&app, &mock, &key).await;
    assert_eq!(
        flow::location(&resp),
        "http://localhost:8080/app/force-password-change?auth_redirect=login_success"
    );
    assert!(common::extract_cookie(&resp, "ygg-csrf").is_some());
    let (_, access) = flow::assert_signed_in_redirect(&resp);

    // The created account must set a first password; its session is restricted until it does.
    let me = flow::current_user(&app, &access).await;
    assert_eq!(me["must_change_password"], true);
    assert_eq!(me["has_password"], false);
    let set = flow::set_first_password(&app, &access, "oidc-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let access = common::extract_cookie(&set, "ygg-access").expect("a new session");

    let links = flow::links(&app, &access).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["provider_key"], key);
    assert_eq!(links[0]["issuer"], mock.issuer);
    assert_eq!(links[0]["subject"], "oidc-subject-1");
    server.stop(true).await;
}

#[actix_web::test]
async fn the_subject_not_the_address_names_the_account() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

    let first = sign_in(&app, &mock, &key).await;
    let (_, first_access) = flow::assert_signed_in_redirect(&first);
    let account = flow::current_user(&app, &first_access).await["id"].clone();
    let set = flow::set_first_password(&app, &first_access, "oidc-first-zvpueqes").await;
    assert_eq!(set.status(), 200);

    // The provider reports another address for the same subject: still the same account.
    mock.set_email("renamed@example.com");
    let second = sign_in(&app, &mock, &key).await;
    let (_, second_access) = flow::assert_signed_in_redirect(&second);
    assert_eq!(
        flow::current_user(&app, &second_access).await["id"],
        account
    );

    // Another subject with the first address is not that account.
    mock.set_subject("oidc-subject-2");
    mock.set_email("oidc-user@example.com");
    let other = sign_in(&app, &mock, &key).await;
    flow::link_page_pending(&other);
    server.stop(true).await;
}

#[actix_web::test]
async fn an_unproven_address_goes_through_the_mail_step() {
    for (case, verified) in [
        ("false", Some(Value::Bool(false))),
        ("missing", None),
        ("no address", Some(Value::Bool(true))),
    ] {
        let (mock, server) = start_mock_external_auth_provider().await;
        if case == "no address" {
            mock.clear_email();
        }
        match verified {
            Some(value) => mock.set_email_verified_claim(value),
            None => mock.clear_email_verified_claim(),
        }
        let state = common::setup().await;
        configure_oidc_public_site_url(&state);
        let app = create_test_app!(state);
        let (admin, _) = register_and_login!(app);
        let key =
            create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

        let resp = sign_in(&app, &mock, &key).await;
        assert!(
            flow::location(&resp).contains("/app/external-auth/confirm-email?pending="),
            "email_verified {case}: the address is not vouched for"
        );
        flow::mail_step_pending(&resp);
        server.stop(true).await;
    }
}

/// With mail delivery configured, the voucher authoritative for the domain still gets the mail
/// step when stored to create accounts after mail confirmation: the switch is not overridden.
#[actix_web::test]
async fn an_authoritative_provider_respects_after_mail_confirmation_with_mail() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let mut options = vouching(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::AfterMailConfirmation;
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;

    let resp = sign_in(&app, &mock, &key).await;
    flow::mail_step_pending(&resp);
    common::flush_mail_outbox(&state).await;
    assert!(
        mailbox.messages().is_empty(),
        "the callback mails nothing: the mail step sends the link"
    );
    server.stop(true).await;
}

/// A provider naming its own `email_verified_claim` reads that claim of the verified ID token:
/// `mail_verified: true` vouches for the address even though the standard `email_verified`
/// claim is false, and a false custom claim leaves the address unproven (refused at the mail
/// step while mail delivery is unconfigured).
#[actix_web::test]
async fn a_configured_email_verified_claim_replaces_the_standard_one() {
    for (claim, vouched) in [
        (serde_json::json!(true), true),
        (serde_json::json!(false), false),
    ] {
        let (mock, server) = start_mock_external_auth_provider().await;
        mock.set_extra_claim("mail_verified", claim);
        mock.set_email_verified(false);
        let state = common::setup().await;
        configure_oidc_public_site_url(&state);
        let app = create_test_app!(state);
        let (admin, _) = register_and_login!(app);
        let mut options = vouching(&mock.issuer);
        options.email_verified_claim = Some("mail_verified".to_owned());
        let key = create_external_auth_provider_with_key(&app, &admin, options).await;

        let resp = sign_in(&app, &mock, &key).await;
        if vouched {
            flow::assert_signed_in_redirect(&resp);
        } else {
            // The default test state configures mail delivery: the unproven address goes to
            // the mail step, which mails its confirmation link.
            assert!(
                !flow::mail_step_pending(&resp).is_empty(),
                "a false custom claim leaves the address to the mail step"
            );
        }
        server.stop(true).await;
    }
}

#[actix_web::test]
async fn a_malformed_email_verified_claim_signs_nobody_in() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.set_email_verified_claim(Value::String("true".to_string()));
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

    flow::assert_error_redirect(&sign_in(&app, &mock, &key).await);
    server.stop(true).await;
}

#[actix_web::test]
async fn after_mail_confirmation_never_creates_at_the_callback() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let mut options = vouching(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::AfterMailConfirmation;
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;

    let resp = sign_in(&app, &mock, &key).await;
    flow::mail_step_pending(&resp);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_linked_identity_signs_in_without_an_address() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);

    mock.clear_email();
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    mock.set_email("oidc-user@example.com");
    mock.set_email_verified(false);
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_disabled_account_cannot_sign_in_through_its_link() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    let (_, access) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    let account = flow::current_user(&app, &access).await["id"]
        .as_i64()
        .expect("the account has an id");

    flow::disable_account(&app, &admin, account).await;
    let resp = sign_in(&app, &mock, &key).await;
    assert_eq!(
        flow::assert_error_redirect(&resp).as_deref(),
        Some(ApiErrorCode::AuthCredentialsFailed.as_str())
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn closed_registration_refuses_a_new_account() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    flow::set_registration_open(&state, false);

    let resp = sign_in(&app, &mock, &key).await;
    assert_eq!(
        flow::assert_error_redirect(&resp).as_deref(),
        Some(ApiErrorCode::AuthRegistrationDisabled.as_str())
    );

    // An identity linked before keeps signing in.
    flow::set_registration_open(&state, true);
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    flow::set_registration_open(&state, false);
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_taken_username_claim_still_creates_the_account() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    // The mock's `preferred_username` is `oidctest`.
    admin_create_user!(app, admin, "oidctest", "someone@example.com", "password123");
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

    let (_, access) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    let created = flow::current_user(&app, &access).await;
    assert_ne!(created["username"], "oidctest");
    assert_eq!(created["email"], "oidc-user@example.com");
    server.stop(true).await;
}

#[actix_web::test]
async fn an_address_outside_the_allowed_domains_is_refused() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.set_email("player@other.test");
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

    let resp = sign_in(&app, &mock, &key).await;
    assert_eq!(
        flow::assert_error_redirect(&resp).as_deref(),
        Some(ApiErrorCode::AuthEmailNotAllowlisted.as_str())
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn a_provider_disabled_after_the_start_refuses_the_callback() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let created = create_external_auth_provider_with(&app, &admin, vouching(&mock.issuer)).await;
    let key = created_provider_key(&created);
    let id = created["data"]["id"]
        .as_i64()
        .expect("the provider has an id");

    let returning = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    flow::update_provider(&app, &admin, id, serde_json::json!({ "enabled": false })).await;
    let resp = flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    assert_eq!(
        flow::assert_error_redirect(&resp).as_deref(),
        Some(ApiErrorCode::ExternalAuthProviderDisabled.as_str())
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn each_provider_of_a_kind_signs_in_through_its_own_flow() {
    let (first_mock, first_server) = start_mock_external_auth_provider().await;
    let (second_mock, second_server) = start_mock_external_auth_provider().await;
    second_mock.set_subject("oidc-subject-2");
    second_mock.set_email("second-user@example.com");
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let first =
        create_external_auth_provider_with_key(&app, &admin, vouching(&first_mock.issuer)).await;
    let mut second_options = vouching(&second_mock.issuer);
    second_options.display_name_prefix = "second".to_string();
    let second = create_external_auth_provider_with_key(&app, &admin, second_options).await;

    // Two browsers, one sign-in each, both coming back to the same callback URL.
    let through_first = start_login(&app, &first_mock, "oidc", &first, RETURN_PATH).await;
    let through_second = start_login(&app, &second_mock, "oidc", &second, RETURN_PATH).await;

    // A state brought back by the other browser is no flow of that browser's: refused, and
    // neither flow is consumed.
    for (state, browser_cookie) in [
        (&through_first.state, &through_second.browser_cookie),
        (&through_second.state, &through_first.browser_cookie),
    ] {
        let resp = flow::finish_callback(&app, state, Some(browser_cookie)).await;
        assert_eq!(
            flow::assert_error_redirect(&resp).as_deref(),
            Some(ApiErrorCode::ExternalAuthStateExpired.as_str())
        );
    }

    // Each sign-in resolves its provider from its own flow; each created account sets its first
    // password before the links are listed.
    for (returning, key) in [(&through_first, &first), (&through_second, &second)] {
        let resp =
            flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
        let (_, access) = flow::assert_signed_in_redirect(&resp);
        let set = flow::set_first_password(&app, &access, "oidc-first-zvpueqes").await;
        assert_eq!(set.status(), 200);
        let access = common::extract_cookie(&set, "ygg-access").expect("a new session");
        let links = flow::links(&app, &access).await;
        assert_eq!(links.len(), 1);
        assert_eq!(links[0]["provider_key"], key.as_str());
    }
    first_server.stop(true).await;
    second_server.stop(true).await;
}

#[actix_web::test]
async fn the_token_exchange_sends_the_redirect_uri_the_sign_in_started_with() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    // The sign-in starts on the second origin; the callback names no origin, so a redirect URI
    // built again at the callback would be the first one's.
    common::apply_setting(
        &state,
        aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
        r#"["http://localhost:8080","http://second.test"]"#,
    );
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/auth/external-auth/oidc/{key}/start"))
        .insert_header(("Host", "second.test"))
        .insert_header(("Origin", "http://second.test"))
        .set_json(serde_json::json!({ "return_path": RETURN_PATH }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let browser_cookie = flow::sign_in_cookie(&resp).expect("the start sets the sign-in's cookie");
    let body: Value = test::read_body_json(resp).await;
    let authorization_url = body["data"]["authorization_url"]
        .as_str()
        .expect("the authorization URL is answered");
    request_mock_authorize(authorization_url).await;
    let authorize = mock.last_authorize_request();
    assert_eq!(
        authorize.redirect_uri,
        format!("http://second.test{CALLBACK_PATH}")
    );

    let resp = flow::finish_callback(&app, &authorize.state, Some(&browser_cookie)).await;
    flow::assert_signed_in_redirect(&resp);
    assert_eq!(mock.last_token_redirect_uri(), authorize.redirect_uri);
    server.stop(true).await;
}

#[actix_web::test]
async fn the_per_provider_callback_is_gone() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    let returning = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/auth/external-auth/oidc/{key}/callback?code=mock-code&state={}",
            urlencoding::encode(&returning.state)
        ))
        .insert_header(("Cookie", returning.browser_cookie.clone()))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 404);

    // The flow is still there for the callback.
    let resp = flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    flow::assert_signed_in_redirect(&resp);
    server.stop(true).await;
}

#[actix_web::test]
async fn an_identity_linked_through_one_provider_does_not_sign_in_through_another() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    // Both providers name the same issuer, so the identity's namespace and subject are the same.
    let first = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    let mut second_options = vouching(&mock.issuer);
    second_options.display_name_prefix = "second".to_string();
    let second = create_external_auth_provider_with_key(&app, &admin, second_options).await;
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &first).await);

    let resp = sign_in(&app, &mock, &second).await;
    assert_eq!(
        flow::assert_error_redirect(&resp).as_deref(),
        Some(ApiErrorCode::ExternalAuthIdentityConflict.as_str())
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn an_id_token_failing_its_checks_signs_nobody_in() {
    type Tamper = fn(&MockOidcProvider);
    let cases: [(&str, Tamper); 4] = [
        ("audience", |mock| mock.set_audience("another-client")),
        ("nonce", |mock| {
            mock.set_nonce_override(Some("another-nonce".to_string()));
        }),
        ("issuer", |mock| {
            mock.set_issuer_override(Some("http://evil.example.test".to_string()));
        }),
        ("oversized subject", |mock| {
            mock.set_subject(&"s".repeat(256))
        }),
    ];
    for (case, tamper) in cases {
        let (mock, server) = start_mock_external_auth_provider().await;
        let state = common::setup().await;
        configure_oidc_public_site_url(&state);
        let app = create_test_app!(state);
        let (admin, _) = register_and_login!(app);
        let key =
            create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
        tamper(&mock);

        let resp = sign_in(&app, &mock, &key).await;
        flow::assert_error_redirect(&resp);
        assert!(
            flow::links(&app, &admin).await.is_empty(),
            "{case}: nothing is linked"
        );
        server.stop(true).await;
    }
}

#[actix_web::test]
async fn links_are_listed_and_removed_by_their_account() {
    let (mock, server) = start_mock_external_auth_provider().await;
    // The address of the account `register_and_login!` makes: its owner links on the link page.
    mock.set_email("test@example.com");
    let (state, clock) = common::setup_with_manual_clock().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (owner, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &owner, vouching(&mock.issuer)).await;
    let returning = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    let pending = flow::link_page_pending(&resp);
    let linked = flow::complete_link(&app, &owner, &returning.browser_cookie, &pending).await;
    assert_eq!(linked.status(), 200);

    let links = flow::links(&app, &owner).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["provider_key"], key);
    assert_eq!(links[0]["subject"], "oidc-subject-1");
    let id = links[0]["id"].as_i64().expect("a link has an id");
    let provider_id = links[0]["provider_id"]
        .as_i64()
        .expect("a link names its provider");

    // Another account can't remove it.
    let (_, other) = {
        mock.set_subject("oidc-subject-2");
        mock.set_email("someone-else@example.com");
        let resp = sign_in(&app, &mock, &key).await;
        let (_, other) = flow::assert_signed_in_redirect(&resp);
        let set = flow::set_first_password(&app, &other, "oidc-first-zvpueqes").await;
        assert_eq!(set.status(), 200);
        (
            String::new(),
            common::extract_cookie(&set, "ygg-access").expect("a new session"),
        )
    };
    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/auth/external-auth/links/{id}"))
        .insert_header(("Cookie", common::access_cookie_header(&other)))
        .insert_header(common::csrf_header_for(&other))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 404);
    assert!(
        common::audit_entries(&state, AuditAction::UserExternalAuthUnlink)
            .await
            .is_empty(),
        "a refused unlink of someone else's link audits nothing"
    );

    clock.advance(chrono::TimeDelta::seconds(601));
    let unlink = || {
        common::request::delete()
            .uri(&format!("/api/v1/auth/external-auth/links/{id}"))
            .insert_header(("Cookie", common::access_cookie_header(&owner)))
            .insert_header(common::csrf_header_for(&owner))
            .to_request()
    };
    assert_eq!(test::call_service(&app, unlink()).await.status(), 200);
    let missing = test::call_service(&app, unlink()).await;
    assert_eq!(missing.status(), 404);
    let missing_body: Value = test::read_body_json(missing).await;
    assert_eq!(missing_body["code"], "external_auth.link_not_found");
    assert!(flow::links(&app, &owner).await.is_empty());

    // The unlink is Forge's flow-level audit now (`identity_unlinked`): the owner as the user,
    // the account as the entity, and the identity (provider row, issuer, subject) in the
    // details — the same shape as every flow event's entry (Forge #946).
    let entries = common::audit_entries(&state, AuditAction::UserExternalAuthUnlink).await;
    assert_eq!(entries.len(), 1, "the unlink is audited once");
    let owner_id = common::accounts::account_by_identifier(&state, "testuser")
        .await
        .expect("the linking account should exist")
        .id();
    assert_eq!(entries[0].user_id, owner_id);
    assert_eq!(entries[0].entity_type.as_str(), "user");
    assert_eq!(entries[0].entity_id, Some(owner_id));
    assert_eq!(entries[0].entity_name.as_deref(), Some("testuser"));
    let details: Value = serde_json::from_str(
        entries[0]
            .details
            .as_deref()
            .expect("the unlink entry carries details"),
    )
    .expect("audit details should be JSON");
    assert_eq!(details["event"], "identity_unlinked");
    assert_eq!(details["identity"]["provider"], provider_id);
    assert_eq!(details["identity"]["issuer"], mock.issuer);
    assert_eq!(details["identity"]["subject"], "oidc-subject-1");
    server.stop(true).await;
}
