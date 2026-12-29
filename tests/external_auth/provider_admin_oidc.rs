//! The administrators' OIDC provider routes (Google, Microsoft, generic OIDC): kinds, create,
//! the connection test of a draft, and what each kind pins or refuses.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use aster_yggdrasil::entities::external_auth_provider;
use aster_yggdrasil::types::audit::{AuditAction, AuditEntityType};
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;
use sea_orm::{ActiveModelTrait, EntityTrait};
use serde_json::Value;
use uuid::Uuid;

use crate::common;
use crate::external_auth::oidc::*;

#[actix_web::test]
async fn admin_provider_api_masks_secret_and_public_list_only_shows_enabled() {
    let (mock_provider, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let created = create_external_auth_provider(
        &app,
        &admin_token,
        &mock_provider.issuer,
        true,
        ExternalAuthAccountCreation::AfterMailConfirmation,
    )
    .await;
    let provider_key = created_provider_key(&created);
    assert!(Uuid::parse_str(&provider_key).is_ok());
    assert_eq!(created["data"]["client_secret"], "***REDACTED***");
    assert_eq!(created["data"]["client_secret_configured"], true);
    assert_eq!(
        created["data"]["icon_url"],
        "/static/external-auth/mock.svg"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["total"], 1);
    assert_eq!(
        list_body["data"]["items"][0]["client_secret"],
        "***REDACTED***"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/providers")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_body: Value = test::read_body_json(resp).await;
    assert_eq!(public_body["data"]["total"], 1);
    assert_eq!(public_body["data"]["items"][0]["key"], provider_key);
    assert_eq!(
        public_body["data"]["items"][0]["icon_url"],
        "/static/external-auth/mock.svg"
    );
    assert!(
        public_body["data"]["items"][0]
            .get("client_secret")
            .is_none()
    );

    let provider_id = created["data"]["id"]
        .as_i64()
        .expect("provider id should be returned");
    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{provider_id}"
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({ "enabled": false }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/providers")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let public_body: Value = test::read_body_json(resp).await;
    assert_eq!(public_body["data"]["total"], 0);
    assert_eq!(public_body["data"]["items"].as_array().unwrap().len(), 0);

    server.stop(true).await;
}

/// The admin answer at `uri` (`GET`, or `PATCH` with `change`), `200`.
async fn admin_answer<S, B, E>(
    app: &S,
    admin_token: &str,
    uri: &str,
    change: Option<Value>,
) -> Value
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: actix_web::body::MessageBody,
    E: std::fmt::Debug,
{
    let req = match change {
        Some(change) => crate::common::request::patch().set_json(change),
        None => crate::common::request::get(),
    }
    .uri(uri)
    .insert_header(("Cookie", common::access_cookie_header(admin_token)))
    .insert_header(common::csrf_header_for(admin_token))
    .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    test::read_body_json(resp).await
}

#[actix_web::test]
async fn every_provider_shows_the_one_callback_url() {
    const CALLBACK_URL: &str = "http://localhost:8080/api/v1/auth/external-auth/callback";
    let (mock_provider, server) = start_mock_external_auth_provider().await;

    // No public site URL: no callback URL to register yet.
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);
    let created = create_external_auth_provider(
        &app,
        &admin_token,
        &mock_provider.issuer,
        true,
        ExternalAuthAccountCreation::AfterMailConfirmation,
    )
    .await;
    assert_eq!(created["data"]["callback_url"], Value::Null);

    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);
    let mut ids = Vec::new();
    for _ in 0..2 {
        let created = create_external_auth_provider(
            &app,
            &admin_token,
            &mock_provider.issuer,
            true,
            ExternalAuthAccountCreation::AfterMailConfirmation,
        )
        .await;
        assert_eq!(created["data"]["callback_url"], CALLBACK_URL);
        ids.push(
            created["data"]["id"]
                .as_i64()
                .expect("the provider has an id"),
        );
    }

    let listed = admin_answer(
        &app,
        &admin_token,
        "/api/v1/admin/external-auth/providers",
        None,
    )
    .await;
    let items = listed["data"]["items"]
        .as_array()
        .expect("the providers are a page");
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|item| item["callback_url"] == CALLBACK_URL)
    );
    for id in ids {
        let uri = format!("/api/v1/admin/external-auth/providers/{id}");
        let fetched = admin_answer(&app, &admin_token, &uri, None).await;
        assert_eq!(fetched["data"]["callback_url"], CALLBACK_URL);
        let change = serde_json::json!({ "enabled": false });
        let updated = admin_answer(&app, &admin_token, &uri, Some(change)).await;
        assert_eq!(updated["data"]["callback_url"], CALLBACK_URL);
    }
    server.stop(true).await;
}

#[actix_web::test]
async fn admin_provider_kind_api_drives_create_contract() {
    let (mock_provider, server) = start_mock_external_auth_provider().await;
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
    let oidc = kinds
        .iter()
        .find(|kind| kind["kind"] == "oidc")
        .expect("OIDC kind should be listed");
    assert_eq!(oidc["protocol"], "oidc");
    assert_eq!(oidc["default_scopes"], "openid email profile");
    assert_eq!(oidc["supports_discovery"], true);
    assert_eq!(oidc["supports_pkce"], true);

    let generic_oauth2 = kinds
        .iter()
        .find(|kind| kind["kind"] == "generic_oauth2")
        .expect("Generic OAuth2 kind should be listed");
    assert_eq!(generic_oauth2["protocol"], "oauth2");
    assert_eq!(generic_oauth2["issuer_url_required"], false);
    assert_eq!(
        generic_oauth2["manual_endpoint_configuration_supported"],
        true
    );
    assert_eq!(generic_oauth2["authorization_url_required"], true);
    assert_eq!(generic_oauth2["token_url_required"], true);
    assert_eq!(generic_oauth2["userinfo_url_required"], true);
    assert_eq!(generic_oauth2["supports_discovery"], false);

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

    let google = kinds
        .iter()
        .find(|kind| kind["kind"] == "google")
        .expect("Google kind should be listed");
    assert_eq!(google["protocol"], "oidc");
    assert_eq!(google["default_scopes"], "openid profile email");
    assert_eq!(google["issuer_url_required"], false);
    assert_eq!(google["manual_endpoint_configuration_supported"], false);
    assert_eq!(google["authorization_url_required"], false);
    assert_eq!(google["token_url_required"], false);
    assert_eq!(google["userinfo_url_required"], false);
    assert_eq!(google["supports_discovery"], true);
    assert_eq!(google["supports_pkce"], true);
    assert_eq!(google["supports_email_verified_claim"], true);

    let microsoft = kinds
        .iter()
        .find(|kind| kind["kind"] == "microsoft")
        .expect("Microsoft kind should be listed");
    assert_eq!(microsoft["protocol"], "oidc");
    assert_eq!(microsoft["default_scopes"], "openid profile email");
    assert_eq!(microsoft["issuer_url_required"], false);
    assert_eq!(microsoft["manual_endpoint_configuration_supported"], false);
    assert_eq!(microsoft["authorization_url_required"], false);
    assert_eq!(microsoft["token_url_required"], false);
    assert_eq!(microsoft["userinfo_url_required"], false);
    assert_eq!(microsoft["supports_discovery"], true);
    assert_eq!(microsoft["supports_pkce"], true);
    assert_eq!(microsoft["supports_email_verified_claim"], false);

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

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "oidc",
            "display_name": "Default Enabled",
            "issuer_url": mock_provider.issuer,
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: Value = test::read_body_json(resp).await;
    assert_eq!(created["data"]["provider_kind"], "oidc");
    assert_eq!(created["data"]["protocol"], "oidc");
    assert_eq!(created["data"]["enabled"], true);
    assert!(Uuid::parse_str(created["data"]["key"].as_str().unwrap()).is_ok());

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "display_name": "Missing Kind",
            "issuer_url": mock_provider.issuer,
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    server.stop(true).await;
}

#[actix_web::test]
async fn admin_google_provider_pins_production_issuer_and_oidc_defaults() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    // Google is a preset provider: manual authorization endpoints are rejected.
    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "google",
            "display_name": "Google",
            "authorization_url": "https://accounts.google.com/o/oauth2/v2/auth",
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "google",
            "display_name": "Google",
            "client_id": TEST_CLIENT_ID,
            "client_secret": "super-secret",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider_kind"], "google");
    assert_eq!(body["data"]["protocol"], "oidc");
    assert_eq!(body["data"]["issuer_url"], Value::Null);
    assert_eq!(body["data"]["options"], serde_json::json!({}));
    assert_eq!(body["data"]["authorization_url"], Value::Null);
    assert_eq!(body["data"]["token_url"], Value::Null);
    assert_eq!(body["data"]["userinfo_url"], Value::Null);
    assert_eq!(body["data"]["scopes"], "openid profile email");
}

#[actix_web::test]
async fn admin_create_and_test_microsoft_provider_uses_oidc_defaults() {
    let (mock_provider, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "microsoft",
            "display_name": "Microsoft",
            "options": { "microsoft": { "tenant": "organizations" } },
            "authorization_url": "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "microsoft",
            "display_name": "Microsoft",
            "options": { "microsoft": { "tenant": "organizations" } },
            "client_id": TEST_CLIENT_ID,
            "client_secret": "super-secret",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider_kind"], "microsoft");
    assert_eq!(body["data"]["protocol"], "oidc");
    assert_eq!(body["data"]["issuer_url"], Value::Null);
    assert_eq!(
        body["data"]["options"]["microsoft"]["tenant"],
        "organizations"
    );
    assert_eq!(body["data"]["authorization_url"], Value::Null);
    assert_eq!(body["data"]["token_url"], Value::Null);
    assert_eq!(body["data"]["userinfo_url"], Value::Null);
    assert_eq!(body["data"]["scopes"], "openid profile email");
    assert_eq!(body["data"]["account_creation"], "after_mail_confirmation");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "microsoft",
            "issuer_url": mock_provider.issuer,
            "client_id": TEST_CLIENT_ID,
            "client_secret": "super-secret",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider"], "Microsoft");
    assert_eq!(body["data"]["issuer"], mock_provider.issuer);
    assert_eq!(
        body["data"]["authorization_endpoint"],
        format!("{}/authorize", mock_provider.issuer)
    );
    assert_eq!(
        body["data"]["token_endpoint"],
        format!("{}/token", mock_provider.issuer)
    );
    assert_eq!(body["data"]["jwks_key_count"], 1);
    assert_eq!(body["data"]["checks"][0]["name"], "discovery");
    assert_eq!(body["data"]["checks"][1]["name"], "jwks");

    server.stop(true).await;
}

#[actix_web::test]
async fn admin_specialized_providers_reject_configurable_connection_urls() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let url_fields = [
        ("issuer_url", "https://idp.example.com"),
        ("authorization_url", "https://idp.example.com/authorize"),
        ("token_url", "https://idp.example.com/token"),
        ("userinfo_url", "https://idp.example.com/userinfo"),
    ];

    for provider_kind in ["github", "google", "microsoft", "qq"] {
        for (field, value) in url_fields {
            let mut payload = serde_json::json!({
                "provider_kind": provider_kind,
                "display_name": provider_kind,
                "client_id": TEST_CLIENT_ID,
                "client_secret": "super-secret",
            });
            payload
                .as_object_mut()
                .unwrap()
                .insert(field.to_string(), Value::String(value.to_string()));
            let req = crate::common::request::post()
                .uri("/api/v1/admin/external-auth/providers")
                .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
                .insert_header(common::csrf_header_for(&admin_token))
                .set_json(payload)
                .to_request();
            let resp = test::call_service(&app, req).await;
            let status = resp.status();
            let body: Value = test::read_body_json(resp).await;
            assert_eq!(status, 400, "{provider_kind} create {field}: {body:#?}");
            assert!(
                body["msg"].as_str().unwrap().contains(field),
                "{provider_kind} create {field}: {body:#?}"
            );
            let expected_code = if field == "issuer_url" {
                "external_auth.issuer_url_not_configurable"
            } else {
                "external_auth.invalid_input"
            };
            assert_eq!(
                body["code"], expected_code,
                "{provider_kind} create {field}: {body:#?}"
            );
        }
    }

    for provider_kind in ["github", "google", "microsoft", "qq"] {
        let req = crate::common::request::post()
            .uri("/api/v1/admin/external-auth/providers")
            .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
            .insert_header(common::csrf_header_for(&admin_token))
            .set_json(serde_json::json!({
                "provider_kind": provider_kind,
                "display_name": provider_kind,
                "client_id": TEST_CLIENT_ID,
                "client_secret": "super-secret",
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201, "{provider_kind}");
        let body: Value = test::read_body_json(resp).await;
        let provider_id = body["data"]["id"].as_i64().unwrap();

        for (field, value) in url_fields {
            let mut payload = serde_json::Map::new();
            payload.insert(field.to_string(), Value::String(value.to_string()));
            let req = crate::common::request::patch()
                .uri(&format!(
                    "/api/v1/admin/external-auth/providers/{provider_id}"
                ))
                .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
                .insert_header(common::csrf_header_for(&admin_token))
                .set_json(Value::Object(payload))
                .to_request();
            let resp = test::call_service(&app, req).await;
            let status = resp.status();
            let body: Value = test::read_body_json(resp).await;
            assert_eq!(status, 400, "{provider_kind} update {field}: {body:#?}");
            assert!(
                body["msg"].as_str().unwrap().contains(field),
                "{provider_kind} update {field}: {body:#?}"
            );
            let expected_code = if field == "issuer_url" {
                "external_auth.issuer_url_not_configurable"
            } else {
                "external_auth.invalid_input"
            };
            assert_eq!(
                body["code"], expected_code,
                "{provider_kind} update {field}: {body:#?}"
            );
        }
    }
}

#[actix_web::test]
async fn admin_microsoft_provider_rejects_issuer_url_configuration() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    for issuer_url in [
        "organizations",
        "https://login.microsoftonline.com/organizations/v2.0",
    ] {
        let req = crate::common::request::post()
            .uri("/api/v1/admin/external-auth/providers")
            .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
            .insert_header(common::csrf_header_for(&admin_token))
            .set_json(serde_json::json!({
                "provider_kind": "microsoft",
                "display_name": "Microsoft",
                "issuer_url": issuer_url,
                "client_id": TEST_CLIENT_ID,
                "client_secret": "super-secret",
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        let status = resp.status();
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(status, 400, "{body:#?}");
        assert!(body["msg"].as_str().unwrap().contains("issuer_url"));
        assert_eq!(body["code"], "external_auth.issuer_url_not_configurable");
    }

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "microsoft",
            "display_name": "Microsoft",
            "options": { "microsoft": { "tenant": "organizations" } },
            "client_id": TEST_CLIENT_ID,
            "client_secret": "super-secret",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    let provider_id = body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{provider_id}"
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "issuer_url": "consumers",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(status, 400, "{body:#?}");
    assert!(body["msg"].as_str().unwrap().contains("issuer_url"));
}

#[actix_web::test]
async fn admin_microsoft_pre_options_rows_backfill_the_embedded_tenant() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);

    // Rows as a release before the per-kind options wrote them: the tenant lives in the
    // issuer URL. The first URL names a Microsoft tenant; the second does not.
    let valid_legacy = microsoft_external_auth_provider_model(
        "microsoft-legacy-valid",
        "https://login.microsoftonline.com/Organizations/v2.0/",
        true,
    )
    .insert(state.writer_db())
    .await
    .expect("valid legacy Microsoft provider should insert");
    let invalid_legacy = microsoft_external_auth_provider_model(
        "microsoft-legacy-invalid",
        "https://idp.example.com/organizations/v2.0",
        true,
    )
    .insert(state.writer_db())
    .await
    .expect("invalid legacy Microsoft provider should insert");

    // The startup repair runs on every boot; run it again over the hand-inserted rows.
    let migrated = aster_yggdrasil::services::auth::external::ensure_microsoft_tenant_options(
        state.writer_db(),
    )
    .await
    .expect("the tenant backfill should succeed");
    assert_eq!(migrated, 1);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{}",
            valid_legacy.id
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["issuer_url"], Value::Null);
    assert_eq!(
        body["data"]["options"]["microsoft"]["tenant"],
        "organizations"
    );

    // The row whose URL does not name a Microsoft tenant stays untouched (the boot repair
    // warns about it); the admin view shows the form's default tenant until the provider is
    // saved again, and the stored URL is not exposed for Microsoft providers.
    let stored = external_auth_provider::Entity::find_by_id(invalid_legacy.id)
        .one(state.writer_db())
        .await
        .expect("the provider lookup should succeed")
        .expect("the invalid legacy row should exist");
    assert_eq!(
        stored.issuer_url.as_deref(),
        Some("https://idp.example.com/organizations/v2.0")
    );
    assert_eq!(stored.options.as_ref(), "{}");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{}",
            invalid_legacy.id
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["issuer_url"], Value::Null);
    assert_eq!(body["data"]["options"]["microsoft"]["tenant"], "common");
}

#[actix_web::test]
async fn admin_tests_external_auth_provider_draft_params_without_persisting() {
    let (mock_provider, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "oidc",
            "issuer_url": mock_provider.issuer,
            "client_id": TEST_CLIENT_ID,
            "client_secret": "super-secret",
            "scopes": "openid email profile",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider"], "OpenID Connect");
    assert_eq!(body["data"]["issuer"], mock_provider.issuer);
    assert_eq!(
        body["data"]["authorization_endpoint"],
        format!("{}/authorize", mock_provider.issuer)
    );
    assert_eq!(
        body["data"]["token_endpoint"],
        format!("{}/token", mock_provider.issuer)
    );
    assert_eq!(body["data"]["jwks_key_count"], 1);
    assert_eq!(body["data"]["checks"][0]["name"], "discovery");
    assert_eq!(body["data"]["checks"][1]["name"], "jwks");

    let providers = external_auth_provider::Entity::find()
        .all(state.writer_db())
        .await
        .expect("providers should query");
    assert!(providers.is_empty());
    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit_entry = common::audit_entries(&state, AuditAction::AdminTestExternalAuthProvider)
        .await
        .into_iter()
        .next()
        .expect("draft test should write an audit log");
    assert_eq!(audit_entry.user_id, 1);
    assert_eq!(
        audit_entry.entity_type,
        AuditEntityType::ExternalAuthProvider
    );
    assert_eq!(audit_entry.entity_name.as_deref(), Some("draft"));
    let details: Value = serde_json::from_str(
        audit_entry
            .details
            .as_deref()
            .expect("audit details should exist"),
    )
    .expect("audit details should parse");
    assert_eq!(details["key"], "draft");
    assert_eq!(details["success"], true);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "oidc",
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit_entry = common::audit_entries(&state, AuditAction::AdminTestExternalAuthProvider)
        .await
        .into_iter()
        .next()
        .expect("failed draft test should write an audit log");
    let details: Value = serde_json::from_str(
        audit_entry
            .details
            .as_deref()
            .expect("audit details should exist"),
    )
    .expect("audit details should parse");
    assert_eq!(details["success"], false);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "oidc",
            "display_name": "Saved IDP",
            "issuer_url": mock_provider.issuer,
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: Value = test::read_body_json(resp).await;
    let provider_id = created["data"]["id"]
        .as_i64()
        .expect("provider id should be returned");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{provider_id}/test"
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["issuer"], mock_provider.issuer);

    let providers = external_auth_provider::Entity::find()
        .all(state.writer_db())
        .await
        .expect("providers should query");
    assert_eq!(providers.len(), 1);

    server.stop(true).await;
}

#[actix_web::test]
async fn admin_external_auth_provider_test_reports_discovery_failures_as_bad_request() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers/test")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({
            "provider_kind": "oidc",
            "issuer_url": "http://127.0.0.1:9",
            "client_id": TEST_CLIENT_ID,
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "external_auth.error");
}

#[actix_web::test]
async fn admin_microsoft_trusted_tenant_must_be_the_configured_tenant_id() {
    const TENANT: &str = "72f988bf-86f1-41af-91ab-2d7cd011db47";
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);
    let create = |tenant: &str, trusted: &str| {
        crate::common::request::post()
            .uri("/api/v1/admin/external-auth/providers")
            .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
            .insert_header(common::csrf_header_for(&admin_token))
            .set_json(serde_json::json!({
                "provider_kind": "microsoft",
                "display_name": "Microsoft",
                "options": { "microsoft": { "tenant": tenant } },
                "client_id": TEST_CLIENT_ID,
                "client_secret": "super-secret",
                "trusted_tenant": trusted,
            }))
            .to_request()
    };

    // A multi-tenant alias, and a tenant other than the configured one, are refused.
    let resp = test::call_service(&app, create("organizations", "organizations")).await;
    assert_eq!(resp.status(), 400);
    let resp =
        test::call_service(&app, create(TENANT, "00000000-0000-0000-0000-000000000001")).await;
    assert_eq!(resp.status(), 400);

    let resp = test::call_service(&app, create(TENANT, TENANT)).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["trusted_tenant"], TENANT);
}

#[actix_web::test]
async fn admin_provider_validation_answers_specific_codes() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    for (payload, expected) in [
        (
            serde_json::json!({
                "provider_kind": "github",
                "display_name": " ",
                "client_id": TEST_CLIENT_ID,
                "client_secret": "super-secret",
            }),
            "external_auth.display_name_invalid",
        ),
        (
            serde_json::json!({
                "provider_kind": "github",
                "display_name": "GitHub",
                "client_id": "  ",
                "client_secret": "super-secret",
            }),
            "external_auth.client_id_invalid",
        ),
        (
            serde_json::json!({
                "provider_kind": "github",
                "display_name": "GitHub",
                "client_id": TEST_CLIENT_ID,
                "client_secret": "super-secret",
                "options": { "microsoft": { "tenant": "organizations" } },
            }),
            "external_auth.provider_options_invalid",
        ),
    ] {
        let req = crate::common::request::post()
            .uri("/api/v1/admin/external-auth/providers")
            .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
            .insert_header(common::csrf_header_for(&admin_token))
            .set_json(payload)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], expected, "{body}");
    }

    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/providers/999999")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "external_auth.provider_not_found");
}
