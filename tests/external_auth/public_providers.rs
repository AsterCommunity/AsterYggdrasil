//! The public provider lists the sign-in page reads: enabled providers only, paginated.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use aster_yggdrasil::types::external_auth::{ExternalAuthProtocol, ExternalAuthProviderKind};
use sea_orm::ActiveValue::Set;
use serde_json::Value;

use crate::common;
use crate::external_auth::insert_provider;
use crate::external_auth::oidc::oidc_external_auth_provider_model;

const ISSUER: &str = "https://id.example.test";

#[actix_web::test]
async fn only_enabled_providers_are_listed() {
    let state = common::setup().await;
    let mut shown = oidc_external_auth_provider_model("example", ISSUER, true, "openid");
    shown.display_name = Set("Example".to_string());
    insert_provider(&state, shown, Some("client-secret")).await;
    insert_provider(
        &state,
        oidc_external_auth_provider_model("hidden", ISSUER, false, "openid"),
        None,
    )
    .await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/providers")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["key"], "example");
    assert_eq!(body["data"]["items"][0]["display_name"], "Example");
    assert_eq!(body["data"]["items"][0]["kind"], "oidc");
}

#[actix_web::test]
async fn provider_lists_are_paginated_by_display_name() {
    let state = common::setup().await;
    for (key, display_name, kind) in [
        ("alpha", "Alpha", ExternalAuthProviderKind::Oidc),
        ("bravo", "Bravo", ExternalAuthProviderKind::GenericOAuth2),
        ("charlie", "Charlie", ExternalAuthProviderKind::Oidc),
    ] {
        let mut provider = oidc_external_auth_provider_model(key, ISSUER, true, "openid");
        provider.display_name = Set(display_name.to_string());
        provider.provider_kind = Set(kind);
        provider.protocol = Set(match kind {
            ExternalAuthProviderKind::GenericOAuth2 => ExternalAuthProtocol::OAuth2,
            ExternalAuthProviderKind::Oidc
            | ExternalAuthProviderKind::GitHub
            | ExternalAuthProviderKind::Google
            | ExternalAuthProviderKind::Microsoft
            | ExternalAuthProviderKind::Qq => ExternalAuthProtocol::Oidc,
        });
        insert_provider(&state, provider, None).await;
    }
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/providers?limit=500")
        .to_request();
    let body: Value = test::read_body_json(test::call_service(&app, req).await).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 3);
    assert_eq!(body["data"]["items"][0]["key"], "alpha");
    assert!(body["data"]["next_cursor"].is_null());

    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/oidc/providers?limit=1")
        .to_request();
    let first: Value = test::read_body_json(test::call_service(&app, req).await).await;
    assert_eq!(first["data"]["limit"], 1);
    assert_eq!(first["data"]["total"], 2);
    assert_eq!(first["data"]["items"][0]["key"], "alpha");
    let cursor = &first["data"]["next_cursor"];
    assert_eq!(cursor["value"], "Alpha");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/auth/external-auth/oidc/providers?limit=1&after_display_name={}&after_id={}",
            cursor["value"]
                .as_str()
                .expect("the cursor names a display name"),
            cursor["id"].as_i64().expect("the cursor names an id")
        ))
        .to_request();
    let second: Value = test::read_body_json(test::call_service(&app, req).await).await;
    assert_eq!(second["data"]["total"], 2);
    assert_eq!(second["data"]["items"][0]["key"], "charlie");
}
