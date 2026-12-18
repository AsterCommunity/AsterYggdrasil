//! The administrators' OAuth 2.0 provider routes (generic OAuth 2.0, GitHub, QQ): kinds, create
//! and the connection test with each kind's fixed endpoints.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use serde_json::Value;

use crate::common;
use crate::external_auth::oauth2::*;

#[actix_web::test]
async fn admin_provider_kind_api_includes_generic_oauth2_contract() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/provider-kinds")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let kinds = body["data"]
        .as_array()
        .expect("provider kind list should be an array");
    assert_eq!(kinds.len(), 6);
    let oauth2 = kinds
        .iter()
        .find(|kind| kind["kind"] == "generic_oauth2")
        .expect("generic OAuth2 kind should be listed");
    assert_eq!(oauth2["protocol"], "oauth2");
    assert_eq!(oauth2["default_scopes"], "openid email profile");
    assert_eq!(oauth2["issuer_url_required"], false);
    assert_eq!(oauth2["manual_endpoint_configuration_supported"], true);
    assert_eq!(oauth2["authorization_url_required"], true);
    assert_eq!(oauth2["token_url_required"], true);
    assert_eq!(oauth2["userinfo_url_required"], true);
    assert_eq!(oauth2["supports_discovery"], false);
    assert_eq!(oauth2["supports_pkce"], true);

    let github = kinds
        .iter()
        .find(|kind| kind["kind"] == "github")
        .expect("GitHub kind should be listed");
    assert_eq!(github["protocol"], "oauth2");
    assert_eq!(github["default_scopes"], "read:user user:email");
    assert_eq!(github["issuer_url_required"], false);
    assert_eq!(github["manual_endpoint_configuration_supported"], false);
    assert_eq!(github["authorization_url_required"], false);
    assert_eq!(github["token_url_required"], false);
    assert_eq!(github["userinfo_url_required"], false);
    assert_eq!(github["supports_discovery"], false);
    assert_eq!(github["supports_pkce"], true);
    assert_eq!(github["supports_email_verified_claim"], false);

    let qq = kinds
        .iter()
        .find(|kind| kind["kind"] == "qq")
        .expect("QQ kind should be listed");
    assert_eq!(qq["protocol"], "oauth2");
    assert_eq!(qq["default_scopes"], "get_user_info");
    assert_eq!(qq["issuer_url_required"], false);
    assert_eq!(qq["manual_endpoint_configuration_supported"], false);
    assert_eq!(qq["authorization_url_required"], false);
    assert_eq!(qq["token_url_required"], false);
    assert_eq!(qq["userinfo_url_required"], false);
    assert_eq!(qq["supports_discovery"], false);
    assert_eq!(qq["supports_pkce"], true);
    assert_eq!(qq["supports_email_verified_claim"], false);
}

#[actix_web::test]
async fn admin_create_and_test_generic_oauth2_provider_requires_manual_endpoints() {
    let (mock_provider, server) = start_mock_oauth2_provider().await;
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Broken OAuth2",
            "client_id": TEST_CLIENT_ID
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let created = create_oauth2_provider_with(
        &app,
        &admin_token,
        TestOAuth2ProviderOptions::mock(&mock_provider.base_url),
    )
    .await;
    assert_eq!(created["data"]["provider_kind"], "generic_oauth2");
    assert_eq!(created["data"]["protocol"], "oauth2");
    assert_eq!(created["data"]["issuer_url"], Value::Null);
    assert_eq!(created["data"]["client_secret"], "***REDACTED***");
    assert_eq!(created["data"]["client_secret_configured"], true);
    assert_eq!(created["data"]["scopes"], "read:user user:email");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "generic_oauth2",
            "authorization_url": format!("{}/authorize", mock_provider.base_url),
            "token_url": format!("{}/token", mock_provider.base_url),
            "userinfo_url": format!("{}/userinfo", mock_provider.base_url),
            "client_id": TEST_CLIENT_ID,
            "client_secret": TEST_CLIENT_SECRET,
            "scopes": "read:user user:email"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider"], "Generic OAuth2");
    assert_eq!(body["data"]["issuer"], Value::Null);
    assert_eq!(
        body["data"]["authorization_endpoint"],
        format!("{}/authorize", mock_provider.base_url)
    );
    assert_eq!(body["data"]["jwks_key_count"], Value::Null);
    assert_eq!(body["data"]["checks"][0]["name"], "manual_endpoints");
    assert_eq!(body["data"]["checks"][1]["name"], "authorization_code");

    server.stop(true).await;
}

#[actix_web::test]
async fn admin_create_and_test_github_provider_uses_fixed_endpoints() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "github",
            "display_name": "GitHub",
            "authorization_url": "https://github.example.test/login/oauth/authorize",
            "client_id": TEST_CLIENT_ID
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "github",
            "display_name": "GitHub",
            "client_id": TEST_CLIENT_ID,
            "client_secret": TEST_CLIENT_SECRET
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider_kind"], "github");
    assert_eq!(body["data"]["protocol"], "oauth2");
    assert_eq!(body["data"]["authorization_url"], Value::Null);
    assert_eq!(body["data"]["token_url"], Value::Null);
    assert_eq!(body["data"]["userinfo_url"], Value::Null);
    assert_eq!(body["data"]["scopes"], "read:user user:email");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "github",
            "client_id": TEST_CLIENT_ID,
            "client_secret": TEST_CLIENT_SECRET
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider"], "GitHub");
    assert_eq!(
        body["data"]["authorization_endpoint"],
        "https://github.com/login/oauth/authorize"
    );
    assert_eq!(
        body["data"]["token_endpoint"],
        "https://github.com/login/oauth/access_token"
    );
    assert_eq!(
        body["data"]["userinfo_endpoint"],
        "https://api.github.com/user"
    );
    assert_eq!(body["data"]["checks"][0]["name"], "github_endpoints");
    assert_eq!(body["data"]["checks"][1]["name"], "verified_primary_email");
}

#[actix_web::test]
async fn admin_create_and_test_qq_provider_uses_fixed_endpoints_and_defaults() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "qq",
            "display_name": "QQ",
            "authorization_url": "https://qq.example.test/oauth2.0/authorize",
            "client_id": TEST_CLIENT_ID
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "qq",
            "display_name": "QQ",
            "client_id": TEST_CLIENT_ID,
            "client_secret": TEST_CLIENT_SECRET
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider_kind"], "qq");
    assert_eq!(body["data"]["protocol"], "oauth2");
    assert_eq!(body["data"]["authorization_url"], Value::Null);
    assert_eq!(body["data"]["token_url"], Value::Null);
    assert_eq!(body["data"]["userinfo_url"], Value::Null);
    assert_eq!(body["data"]["scopes"], "get_user_info");
    assert_eq!(body["data"]["account_creation"], "after_mail_confirmation");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "qq",
            "client_id": TEST_CLIENT_ID,
            "client_secret": TEST_CLIENT_SECRET
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider"], "QQ");
    assert_eq!(body["data"]["issuer"], format!("qq:{TEST_CLIENT_ID}"));
    assert_eq!(
        body["data"]["authorization_endpoint"],
        "https://graph.qq.com/oauth2.0/authorize"
    );
    assert_eq!(
        body["data"]["token_endpoint"],
        "https://graph.qq.com/oauth2.0/token"
    );
    assert_eq!(
        body["data"]["userinfo_endpoint"],
        "https://graph.qq.com/user/get_user_info"
    );
    assert_eq!(body["data"]["checks"][0]["name"], "qq_endpoints");
    assert_eq!(body["data"]["checks"][1]["name"], "qq_openid");
}
