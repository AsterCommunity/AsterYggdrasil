//! Generic OAuth 2.0 sign-in on Forge's flows, through the routes: the authorization request, the
//! token request's client authentication, the user-info claims, and refusals.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::{body::MessageBody, dev::ServiceResponse};
use aster_yggdrasil::api::api_error_code::ApiErrorCode;
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;
use serde_json::Value;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oauth2::mock::MockOAuth2Provider;
use crate::external_auth::oauth2::{
    TEST_CLIENT_ID, TestOAuth2ProviderOptions, TokenAuthObservation,
    configure_oauth2_public_site_url, create_oauth2_provider_with, created_provider_key,
    start_login, start_mock_oauth2_provider,
};

const KIND: &str = "generic_oauth2";
const RETURN_PATH: &str = "/app/account/wardrobe";

/// A provider that creates accounts at once and vouches for `example.com` addresses.
fn vouching(base_url: &str) -> TestOAuth2ProviderOptions {
    TestOAuth2ProviderOptions {
        account_creation: ExternalAuthAccountCreation::Immediate,
        authoritative_domains: vec!["example.com".to_string()],
        ..TestOAuth2ProviderOptions::mock(base_url)
    }
}

async fn sign_in<S, B, E>(app: &S, mock: &MockOAuth2Provider, key: &str) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let returning = start_login(app, mock, KIND, key, RETURN_PATH).await;
    flow::finish_callback(app, &returning.state, Some(&returning.browser_cookie)).await
}

#[actix_web::test]
async fn start_asks_for_a_code_with_pkce_and_no_nonce() {
    let (mock, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let created = create_oauth2_provider_with(
        &app,
        &admin,
        TestOAuth2ProviderOptions::mock(&mock.base_url),
    )
    .await;
    let key = created_provider_key(&created);

    let returning = start_login(&app, &mock, KIND, &key, RETURN_PATH).await;
    let authorize = mock.last_authorize_request();
    assert_eq!(authorize.response_type, "code");
    assert_eq!(authorize.client_id, TEST_CLIENT_ID);
    assert_eq!(
        authorize.redirect_uri,
        "http://localhost:8080/api/v1/auth/external-auth/callback"
    );
    assert_eq!(authorize.scope.as_deref(), Some("read:user user:email"));
    assert_eq!(authorize.state, returning.state);
    assert_eq!(authorize.code_challenge_method.as_deref(), Some("S256"));
    assert!(
        authorize
            .code_challenge
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(authorize.nonce, None);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_vouched_sign_in_reads_the_user_info_and_posts_the_client_secret_once() {
    let (mock, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = created_provider_key(
        &create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await,
    );

    let resp = sign_in(&app, &mock, &key).await;
    assert_eq!(
        flow::location(&resp),
        "http://localhost:8080/app/force-password-change?auth_redirect=login_success"
    );
    let (_, access) = flow::assert_signed_in_redirect(&resp);
    let me = flow::current_user(&app, &access).await;
    assert_eq!(me["must_change_password"], true);
    assert_eq!(me["has_password"], false);
    let set = flow::set_first_password(&app, &access, "oauth2-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let access = common::extract_cookie(&set, "ygg-access").expect("a new session");
    let links = flow::links(&app, &access).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["issuer"], mock.base_url);
    assert_eq!(links[0]["subject"], "oauth2-subject-1");
    assert_eq!(links[0]["email_snapshot"], "oauth2-user@example.com");
    assert_eq!(
        mock.token_auth_observations(),
        vec![TokenAuthObservation::Post]
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn a_public_client_sends_no_secret() {
    let (mock, server) = start_mock_oauth2_provider().await;
    mock.set_expected_token_auth(TokenAuthObservation::None);
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let created = create_oauth2_provider_with(
        &app,
        &admin,
        TestOAuth2ProviderOptions {
            client_secret: None,
            ..vouching(&mock.base_url)
        },
    )
    .await;
    assert_eq!(created["data"]["client_secret"], Value::Null);
    assert_eq!(created["data"]["client_secret_configured"], false);
    let key = created_provider_key(&created);

    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    assert_eq!(
        mock.token_auth_observations(),
        vec![TokenAuthObservation::None]
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn the_local_address_policy_does_not_apply_to_external_accounts() {
    let (mock, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    for (key, value) in [
        (
            aster_yggdrasil::config::auth_runtime::AUTH_LOCAL_EMAIL_ALLOWLIST.key(),
            r#"["other.test"]"#,
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_LOCAL_EMAIL_BLOCKLIST.key(),
            r#"["example.com"]"#,
        ),
    ] {
        crate::common::apply_setting(&state, key, value);
    }
    let key = created_provider_key(
        &create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await,
    );

    let (_, access) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    assert_eq!(
        flow::current_user(&app, &access).await["email"],
        "oauth2-user@example.com"
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn an_unproven_address_goes_through_the_mail_step() {
    for (case, email, verified) in [
        ("unverified", Some("unverified@example.com"), Some(false)),
        ("missing", None, None),
    ] {
        let (mock, server) = start_mock_oauth2_provider().await;
        mock.set_email(email);
        mock.set_email_verified(verified);
        let state = common::setup().await;
        configure_oauth2_public_site_url(&state);
        let app = create_test_app!(state);
        let (admin, _) = register_and_login!(app);
        let key = created_provider_key(
            &create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await,
        );

        let resp = sign_in(&app, &mock, &key).await;
        assert!(
            flow::location(&resp).contains("/app/external-auth/confirm-email?pending="),
            "{case}: no account without a proven address"
        );
        server.stop(true).await;
    }
}

#[actix_web::test]
async fn a_malformed_email_claim_signs_nobody_in() {
    let (mock, server) = start_mock_oauth2_provider().await;
    mock.set_email(Some("not-an-email"));
    mock.set_email_verified(Some(true));
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = created_provider_key(
        &create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await,
    );

    flow::assert_error_redirect(&sign_in(&app, &mock, &key).await);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_linked_identity_signs_in_without_a_proven_address() {
    let (mock, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = created_provider_key(
        &create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await,
    );
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);

    mock.set_email_verified(Some(false));
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    mock.set_email(None);
    mock.set_email_verified(None);
    flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_replayed_or_subjectless_callback_signs_nobody_in() {
    let (mock, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let key = created_provider_key(
        &create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await,
    );

    let returning = start_login(&app, &mock, KIND, &key, RETURN_PATH).await;
    let first =
        flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    flow::assert_signed_in_redirect(&first);
    let replay =
        flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    flow::assert_error_redirect(&replay);

    mock.set_subject(None);
    flow::assert_error_redirect(&sign_in(&app, &mock, &key).await);
    server.stop(true).await;
}

#[actix_web::test]
async fn a_disabled_provider_or_account_refuses_the_callback() {
    let (mock, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    configure_oauth2_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let created = create_oauth2_provider_with(&app, &admin, vouching(&mock.base_url)).await;
    let key = created_provider_key(&created);
    let id = created["data"]["id"]
        .as_i64()
        .expect("the provider has an id");
    let (_, access) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    let set = flow::set_first_password(&app, &access, "oauth2-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let access = common::extract_cookie(&set, "ygg-access").expect("a new session");
    let account = flow::current_user(&app, &access).await["id"]
        .as_i64()
        .expect("the account has an id");

    let returning = start_login(&app, &mock, KIND, &key, RETURN_PATH).await;
    flow::update_provider(&app, &admin, id, serde_json::json!({ "enabled": false })).await;
    let resp = flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    assert_eq!(
        flow::assert_error_redirect(&resp).as_deref(),
        Some(ApiErrorCode::ExternalAuthProviderDisabled.as_str())
    );

    flow::update_provider(&app, &admin, id, serde_json::json!({ "enabled": true })).await;
    flow::disable_account(&app, &admin, account).await;
    assert_eq!(
        flow::assert_error_redirect(&sign_in(&app, &mock, &key).await).as_deref(),
        Some(ApiErrorCode::AuthCredentialsFailed.as_str())
    );
    server.stop(true).await;
}
