//! Integration tests for administrator external auth routes.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::test;
use serde_json::Value;

#[actix_web::test]
async fn admin_external_auth_requires_authentication() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/providers")
        .to_request();
    assert_service_status!(app, req, 401);
}

#[actix_web::test]
async fn admin_external_auth_crud_never_returns_secret_and_exposes_public_provider() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
        r#"["http://localhost:8080"]"#,
    );
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Example IdP",
            "authorization_url": "http://127.0.0.1/authorize",
            "token_url": "http://127.0.0.1/token",
            "userinfo_url": "http://127.0.0.1/userinfo",
            "client_id": "client-id",
            "client_secret": "client-secret",
            "icon_url": "/static/external-auth/example.svg",
            "scopes": "email profile",
            "enabled": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    let provider_id = body["data"]["id"]
        .as_i64()
        .expect("provider id should be returned");
    let provider_key = body["data"]["key"]
        .as_str()
        .expect("provider key should be returned")
        .to_string();
    assert_eq!(body["data"]["provider_kind"], "generic_oauth2");
    assert!(body["data"].get("client_secret").is_none());
    assert_eq!(body["data"]["client_secret_configured"], true);
    assert_eq!(
        body["data"]["icon_url"],
        "/static/external-auth/example.svg"
    );

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?action=admin_create_external_auth_provider&limit=1")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let audit_entry = &body["data"]["items"][0];
    let details: Value = serde_json::from_str(audit_entry["details"].as_str().unwrap()).unwrap();
    assert_eq!(details["kind"], "generic_oauth2");
    assert_eq!(
        audit_entry["presentation"]["detail"]["params"]["kind"],
        "generic_oauth2"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/provider-kinds")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(
        body["data"]
            .as_array()
            .expect("provider kind list should be an array")
            .iter()
            .any(|kind| kind["kind"] == "oidc")
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["key"], provider_key);
    assert!(body["data"]["items"][0].get("client_secret").is_none());

    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{provider_id}"
        ))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "display_name": "Example Login"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["display_name"], "Example Login");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{provider_id}/test"
        ))
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["provider"], "Generic OAuth2");
    assert!(
        body["data"]["checks"]
            .as_array()
            .expect("checks should be an array")
            .iter()
            .all(|check| check["success"].as_bool().unwrap_or(false))
    );

    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/generic_oauth2/providers")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["key"], provider_key);
    assert_eq!(
        body["data"]["items"][0]["icon_url"],
        "/static/external-auth/example.svg"
    );

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/auth/external-auth/generic_oauth2/{provider_key}/start"
        ))
        .insert_header(("Origin", "http://localhost:8080"))
        .set_json(serde_json::json!({
            "return_path": "/dashboard"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let authorize_url = body["data"]["authorization_url"]
        .as_str()
        .expect("authorization URL should be returned");
    assert!(authorize_url.starts_with("http://127.0.0.1/authorize?"));
    assert!(authorize_url.contains("client_id=client-id"));
    assert!(authorize_url.contains("state="));
}

#[actix_web::test]
async fn admin_external_auth_provider_secret_update_semantics() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    // The old redacted placeholder is an ordinary secret value now: a provider whose real
    // secret happens to be that literal stores it like any other.
    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Secret Semantics",
            "authorization_url": "http://127.0.0.1/authorize",
            "token_url": "http://127.0.0.1/token",
            "userinfo_url": "http://127.0.0.1/userinfo",
            "client_id": "client-id",
            "client_secret": "***REDACTED***"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    let provider_id = body["data"]["id"].as_i64().expect("provider id");
    assert!(body["data"].get("client_secret").is_none());
    assert_eq!(body["data"]["client_secret_configured"], true);

    let uri = format!("/api/v1/admin/external-auth/providers/{provider_id}");
    for (change, configured) in [
        (serde_json::json!({ "enabled": false }), true),
        (serde_json::json!({ "client_secret": null }), false),
        (
            serde_json::json!({ "client_secret": "***REDACTED***" }),
            true,
        ),
        (
            serde_json::json!({ "client_secret": "second-secret" }),
            true,
        ),
        (serde_json::json!({ "client_secret": "   " }), false),
    ] {
        let req = crate::common::request::patch()
            .uri(&uri)
            .insert_header(common::bearer_header(&token))
            .set_json(change)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        assert!(body["data"].get("client_secret").is_none());
        assert_eq!(body["data"]["client_secret_configured"], configured);
    }
}

#[actix_web::test]
async fn admin_external_auth_rejects_immutable_or_legacy_request_fields() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    for payload in [
        serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Legacy key",
            "authorization_url": "http://127.0.0.1/authorize",
            "token_url": "http://127.0.0.1/token",
            "userinfo_url": "http://127.0.0.1/userinfo",
            "client_id": "client-id",
            "key": "manual-key"
        }),
        serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Legacy slug",
            "authorization_url": "http://127.0.0.1/authorize",
            "token_url": "http://127.0.0.1/token",
            "userinfo_url": "http://127.0.0.1/userinfo",
            "client_id": "client-id",
            "slug": "manual-slug"
        }),
        serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Legacy kind alias",
            "authorization_url": "http://127.0.0.1/authorize",
            "token_url": "http://127.0.0.1/token",
            "userinfo_url": "http://127.0.0.1/userinfo",
            "client_id": "client-id",
            "kind": "generic_oauth2"
        }),
    ] {
        let req = crate::common::request::post()
            .uri("/api/v1/admin/external-auth/providers")
            .insert_header(common::bearer_header(&token))
            .set_json(payload)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
    }

    let req = crate::common::request::post()
        .uri("/api/v1/admin/external-auth/providers")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "provider_kind": "generic_oauth2",
            "display_name": "Mutable fields baseline",
            "authorization_url": "http://127.0.0.1/authorize",
            "token_url": "http://127.0.0.1/token",
            "userinfo_url": "http://127.0.0.1/userinfo",
            "client_id": "client-id"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    let provider_id = body["data"]["id"].as_i64().expect("provider id");

    for payload in [
        serde_json::json!({ "key": "patched-key" }),
        serde_json::json!({ "slug": "patched-slug" }),
        serde_json::json!({ "kind": "google" }),
        serde_json::json!({ "provider_kind": "google" }),
    ] {
        let req = crate::common::request::patch()
            .uri(&format!(
                "/api/v1/admin/external-auth/providers/{provider_id}"
            ))
            .insert_header(common::bearer_header(&token))
            .set_json(payload)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
    }
}
