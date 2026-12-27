#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

pub mod dex;
pub mod mock;

pub use dex::{
    DEX_TEST_IMAGE_TAG, DEX_TEST_USER_EMAIL, DEX_TEST_USER_SUBJECT, complete_dex_password_login,
    dex_config, reserve_localhost_port, wait_for_dex_discovery,
};
pub use mock::start_mock_external_auth_provider;

use actix_web::{body::MessageBody, dev::ServiceResponse, test};
use aster_yggdrasil::entities::external_auth_provider;
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;
use sea_orm::ActiveValue::Set;
use serde_json::Value;
use std::time::Duration as StdDuration;

use super::flow::{self, ReturningSignIn};
use crate::common;

pub const TEST_CLIENT_ID: &str = "aster-test-client";
const MOCK_AUTHORIZE_TIMEOUT: StdDuration = StdDuration::from_secs(5);

pub async fn request_mock_authorize(auth_url: &str) {
    let client = reqwest::Client::builder()
        .timeout(MOCK_AUTHORIZE_TIMEOUT)
        .build()
        .expect("mock authorize reqwest client should build");
    client
        .get(auth_url)
        .send()
        .await
        .expect("mock authorize request should succeed");
}

pub async fn create_external_auth_provider<S, B, E>(
    app: &S,
    admin_token: &str,
    issuer_url: &str,
    enabled: bool,
    account_creation: ExternalAuthAccountCreation,
) -> Value
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut options = TestOidcProviderOptions::mock(issuer_url);
    options.enabled = enabled;
    options.account_creation = account_creation;
    create_external_auth_provider_with(app, admin_token, options).await
}

pub async fn create_external_auth_provider_key<S, B, E>(
    app: &S,
    admin_token: &str,
    issuer_url: &str,
    enabled: bool,
    account_creation: ExternalAuthAccountCreation,
) -> String
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let created =
        create_external_auth_provider(app, admin_token, issuer_url, enabled, account_creation)
            .await;
    created_provider_key(&created)
}

pub async fn create_external_auth_provider_with_key<S, B, E>(
    app: &S,
    admin_token: &str,
    options: TestOidcProviderOptions,
) -> String
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let created = create_external_auth_provider_with(app, admin_token, options).await;
    created_provider_key(&created)
}

pub struct TestOidcProviderOptions {
    pub display_name_prefix: String,
    pub issuer_url: String,
    pub enabled: bool,
    pub account_creation: ExternalAuthAccountCreation,
    pub allowed_domains: Vec<String>,
    pub authoritative_domains: Vec<String>,
    /// The provider row's `email_verified_claim`: the ID token claim that vouches for the
    /// address when the standard `email_verified` claim does not.
    pub email_verified_claim: Option<String>,
}

impl TestOidcProviderOptions {
    pub fn mock(issuer_url: &str) -> Self {
        Self {
            display_name_prefix: "mock".to_string(),
            issuer_url: issuer_url.to_string(),
            enabled: true,
            account_creation: ExternalAuthAccountCreation::AfterMailConfirmation,
            allowed_domains: vec!["example.com".to_string()],
            authoritative_domains: Vec::new(),
            email_verified_claim: None,
        }
    }
}

pub async fn create_external_auth_provider_with<S, B, E>(
    app: &S,
    admin_token: &str,
    options: TestOidcProviderOptions,
) -> Value
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut payload = serde_json::json!({
        "provider_kind": "oidc",
        "display_name": format!("{} OIDC", options.display_name_prefix),
        "icon_url": "/static/external-auth/mock.svg",
        "issuer_url": options.issuer_url,
        "client_id": TEST_CLIENT_ID,
        "client_secret": "super-secret",
        "enabled": options.enabled,
        "account_creation": options.account_creation,
        "allowed_domains": options.allowed_domains,
        "authoritative_domains": options.authoritative_domains
    });
    if let Some(claim) = &options.email_verified_claim {
        payload["email_verified_claim"] = serde_json::json!(claim);
    }
    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .set_json(payload)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 201);
    test::read_body_json(resp).await
}

pub fn created_provider_key(created: &Value) -> String {
    created["data"]["key"]
        .as_str()
        .expect("provider key should be returned")
        .to_string()
}

pub fn external_auth_provider_model(
    key: &str,
    issuer_url: &str,
    enabled: bool,
) -> external_auth_provider::ActiveModel {
    oidc_external_auth_provider_model(key, issuer_url, enabled, "openid email profile")
}

pub fn oidc_external_auth_provider_model(
    key: &str,
    issuer_url: &str,
    enabled: bool,
    scopes: &str,
) -> external_auth_provider::ActiveModel {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        key: Set(key.to_string()),
        display_name: Set(format!("{key} provider")),
        icon_url: Set(None),
        provider_kind: Set(aster_yggdrasil::types::external_auth::ExternalAuthProviderKind::Oidc),
        protocol: Set(aster_yggdrasil::types::external_auth::ExternalAuthProtocol::Oidc),
        options: Set(
            aster_yggdrasil::types::external_auth::StoredExternalAuthProviderOptions::empty(),
        ),
        issuer_url: Set(Some(issuer_url.to_string())),
        authorization_url: Set(None),
        token_url: Set(None),
        userinfo_url: Set(None),
        client_id: Set(TEST_CLIENT_ID.to_string()),
        sealed_client_secret: Set(None),
        scopes: Set(scopes.to_string()),
        enabled: Set(enabled),
        account_creation: Set(ExternalAuthAccountCreation::AfterMailConfirmation),
        subject_claim: Set(None),
        username_claim: Set(None),
        display_name_claim: Set(None),
        email_claim: Set(None),
        email_verified_claim: Set(None),
        groups_claim: Set(None),
        avatar_url_claim: Set(None),
        allowed_domains: Set(None),
        authoritative_domains: Set(None),
        trusted_tenant: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
}

pub fn microsoft_external_auth_provider_model(
    key: &str,
    issuer_url: &str,
    enabled: bool,
) -> external_auth_provider::ActiveModel {
    external_auth_provider::ActiveModel {
        provider_kind: Set(
            aster_yggdrasil::types::external_auth::ExternalAuthProviderKind::Microsoft,
        ),
        options: Set(
            aster_yggdrasil::types::external_auth::StoredExternalAuthProviderOptions::empty(),
        ),
        scopes: Set("openid profile email".to_string()),
        subject_claim: Set(Some("sub".to_string())),
        display_name_claim: Set(Some("name".to_string())),
        email_claim: Set(Some("email".to_string())),
        email_verified_claim: Set(None),
        avatar_url_claim: Set(None),
        ..oidc_external_auth_provider_model(key, issuer_url, enabled, "openid profile email")
    }
}

pub fn configure_oidc_public_site_url(state: &aster_yggdrasil::runtime::AppState) {
    crate::common::apply_setting(
        state,
        aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
        r#"["http://localhost:8080"]"#,
    );
}

/// Starts a sign-in through the `kind` provider `provider_key` and lets the mock provider take
/// the authorization request, as the browser would: answers the callback's state and the
/// browser's sign-in cookie.
pub async fn start_login<S, B, E>(
    app: &S,
    mock_provider: &mock::MockOidcProvider,
    kind: &str,
    provider_key: &str,
    return_path: &str,
) -> ReturningSignIn
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let started = flow::start_sign_in(app, kind, provider_key, return_path).await;
    request_mock_authorize(&started.authorization_url).await;
    ReturningSignIn {
        state: mock_provider.last_authorize_request().state,
        browser_cookie: started.browser_cookie,
    }
}
