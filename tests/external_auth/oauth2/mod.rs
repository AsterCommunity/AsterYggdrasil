#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

pub mod mock;

pub use mock::{GitHubEmailEntry, TokenAuthObservation, start_mock_oauth2_provider};

use actix_web::{body::MessageBody, dev::ServiceResponse, test};
use aster_yggdrasil::entities::external_auth_provider;
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;
use sea_orm::ActiveValue::Set;
use serde_json::Value;
use std::time::Duration as StdDuration;

use super::flow::{self, ReturningSignIn};
use crate::common;

pub const TEST_CLIENT_ID: &str = "aster-test-client";
pub const TEST_CLIENT_SECRET: &str = "super-secret";
const MOCK_AUTHORIZE_TIMEOUT: StdDuration = StdDuration::from_secs(5);

async fn request_mock_authorize(auth_url: &str) {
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

pub struct TestOAuth2ProviderOptions {
    pub base_url: String,
    pub client_secret: Option<String>,
    pub enabled: bool,
    pub account_creation: ExternalAuthAccountCreation,
    pub allowed_domains: Vec<String>,
    pub authoritative_domains: Vec<String>,
}

impl TestOAuth2ProviderOptions {
    pub fn mock(base_url: &str) -> Self {
        Self {
            base_url: base_url.to_string(),
            client_secret: Some(TEST_CLIENT_SECRET.to_string()),
            enabled: true,
            account_creation: ExternalAuthAccountCreation::AfterMailConfirmation,
            allowed_domains: vec!["example.com".to_string()],
            authoritative_domains: Vec::new(),
        }
    }
}

pub async fn create_oauth2_provider_with<S, B, E>(
    app: &S,
    admin_token: &str,
    options: TestOAuth2ProviderOptions,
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
        "provider_kind": "generic_oauth2",
        "display_name": "Generic OAuth2",
        "authorization_url": format!("{}/authorize", options.base_url),
        "token_url": format!("{}/token", options.base_url),
        "userinfo_url": format!("{}/userinfo", options.base_url),
        "client_id": TEST_CLIENT_ID,
        "scopes": "read:user user:email",
        "enabled": options.enabled,
        "account_creation": options.account_creation,
        "subject_claim": "id",
        "username_claim": "login",
        "display_name_claim": "name",
        "email_claim": "email",
        "email_verified_claim": "email_verified",
        "allowed_domains": options.allowed_domains,
        "authoritative_domains": options.authoritative_domains
    });
    if let Some(client_secret) = options.client_secret {
        payload["client_secret"] = serde_json::json!(client_secret);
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

pub fn configure_oauth2_public_site_url(state: &aster_yggdrasil::runtime::AppState) {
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
    mock_provider: &mock::MockOAuth2Provider,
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

pub fn external_auth_provider_model(
    key: &str,
    base_url: &str,
    enabled: bool,
) -> external_auth_provider::ActiveModel {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        key: Set(key.to_string()),
        display_name: Set(format!("{key} provider")),
        icon_url: Set(None),
        provider_kind: Set(
            aster_yggdrasil::types::external_auth::ExternalAuthProviderKind::GenericOAuth2,
        ),
        protocol: Set(aster_yggdrasil::types::external_auth::ExternalAuthProtocol::OAuth2),
        options: Set(
            aster_yggdrasil::types::external_auth::StoredExternalAuthProviderOptions::empty(),
        ),
        issuer_url: Set(None),
        authorization_url: Set(Some(format!("{base_url}/authorize"))),
        token_url: Set(Some(format!("{base_url}/token"))),
        userinfo_url: Set(Some(format!("{base_url}/userinfo"))),
        client_id: Set(TEST_CLIENT_ID.to_string()),
        sealed_client_secret: Set(None),
        scopes: Set("read:user user:email".to_string()),
        enabled: Set(enabled),
        account_creation: Set(ExternalAuthAccountCreation::AfterMailConfirmation),
        subject_claim: Set(Some("id".to_string())),
        username_claim: Set(Some("login".to_string())),
        display_name_claim: Set(Some("name".to_string())),
        email_claim: Set(Some("email".to_string())),
        email_verified_claim: Set(Some("email_verified".to_string())),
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

pub fn generic_oauth2_provider_model(
    key: &str,
    base_url: &str,
    enabled: bool,
) -> external_auth_provider::ActiveModel {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        key: Set(key.to_string()),
        display_name: Set(format!("{key} provider")),
        icon_url: Set(None),
        provider_kind: Set(
            aster_yggdrasil::types::external_auth::ExternalAuthProviderKind::GenericOAuth2,
        ),
        protocol: Set(aster_yggdrasil::types::external_auth::ExternalAuthProtocol::OAuth2),
        options: Set(
            aster_yggdrasil::types::external_auth::StoredExternalAuthProviderOptions::empty(),
        ),
        issuer_url: Set(None),
        authorization_url: Set(Some(format!("{base_url}/authorize"))),
        token_url: Set(Some(format!("{base_url}/token"))),
        userinfo_url: Set(Some(format!("{base_url}/userinfo"))),
        client_id: Set(TEST_CLIENT_ID.to_string()),
        sealed_client_secret: Set(None),
        scopes: Set("read:user user:email".to_string()),
        enabled: Set(enabled),
        account_creation: Set(ExternalAuthAccountCreation::AfterMailConfirmation),
        subject_claim: Set(Some("id".to_string())),
        username_claim: Set(Some("login".to_string())),
        display_name_claim: Set(Some("name".to_string())),
        email_claim: Set(Some("email".to_string())),
        email_verified_claim: Set(Some("email_verified".to_string())),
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

pub fn github_external_auth_provider_model(
    key: &str,
    base_url: &str,
    enabled: bool,
) -> external_auth_provider::ActiveModel {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        key: Set(key.to_string()),
        display_name: Set(format!("{key} provider")),
        icon_url: Set(None),
        provider_kind: Set(aster_yggdrasil::types::external_auth::ExternalAuthProviderKind::GitHub),
        protocol: Set(aster_yggdrasil::types::external_auth::ExternalAuthProtocol::OAuth2),
        options: Set(
            aster_yggdrasil::types::external_auth::StoredExternalAuthProviderOptions::empty(),
        ),
        issuer_url: Set(None),
        authorization_url: Set(Some(format!("{base_url}/authorize"))),
        token_url: Set(Some(format!("{base_url}/token"))),
        userinfo_url: Set(Some(format!("{base_url}/user"))),
        client_id: Set(TEST_CLIENT_ID.to_string()),
        sealed_client_secret: Set(None),
        scopes: Set("read:user user:email".to_string()),
        enabled: Set(enabled),
        account_creation: Set(ExternalAuthAccountCreation::Immediate),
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

pub fn qq_external_auth_provider_model(
    key: &str,
    base_url: &str,
    enabled: bool,
) -> external_auth_provider::ActiveModel {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    external_auth_provider::ActiveModel {
        key: Set(key.to_string()),
        display_name: Set(format!("{key} provider")),
        icon_url: Set(None),
        provider_kind: Set(aster_yggdrasil::types::external_auth::ExternalAuthProviderKind::Qq),
        protocol: Set(aster_yggdrasil::types::external_auth::ExternalAuthProtocol::OAuth2),
        options: Set(
            aster_yggdrasil::types::external_auth::StoredExternalAuthProviderOptions::empty(),
        ),
        issuer_url: Set(None),
        authorization_url: Set(Some(format!("{base_url}/authorize"))),
        token_url: Set(Some(format!("{base_url}/qq/token"))),
        userinfo_url: Set(Some(format!("{base_url}/qq/get_user_info"))),
        client_id: Set(TEST_CLIENT_ID.to_string()),
        sealed_client_secret: Set(None),
        scopes: Set("get_user_info".to_string()),
        enabled: Set(enabled),
        account_creation: Set(ExternalAuthAccountCreation::Immediate),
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
