//! Integration tests for public frontend bootstrap routes.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::{http::header, test};
use aster_yggdrasil::config::auth_runtime::AUTH_ALLOW_USER_REGISTRATION;
use aster_yggdrasil::config::branding::{
    BRANDING_DESCRIPTION, BRANDING_FAVICON_URL, BRANDING_TITLE, BRANDING_WORDMARK_DARK_URL,
};
use aster_yggdrasil::config::site_url::PUBLIC_SITE_URL;
use aster_yggdrasil::config::yggdrasil::{
    DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS, DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES,
};
use aster_yggdrasil::config::yggdrasil::{
    YGGDRASIL_ALLOW_CAPE_UPLOAD, YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN, YGGDRASIL_ALLOW_SKIN_UPLOAD,
    YGGDRASIL_MAX_TEXTURE_PIXELS, YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES, YGGDRASIL_PUBLIC_BASE_URL,
    YGGDRASIL_SERVER_NAME, YGGDRASIL_SKIN_DOMAINS,
};
use serde_json::Value;

#[actix_web::test]
async fn public_frontend_config_returns_default_bootstrap_config() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/pub/frontend-config")
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=60")
    );
    assert_eq!(
        resp.headers()
            .get(header::VARY)
            .and_then(|value| value.to_str().ok()),
        Some("Authorization, Cookie")
    );

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "success");
    assert_eq!(body["data"]["version"], 1);
    assert_eq!(body["data"]["branding"]["title"], "AsterYggdrasil");
    assert_eq!(body["data"]["branding"]["favicon_url"], "/favicon.svg");
    assert_eq!(body["data"]["branding"]["site_urls"], serde_json::json!([]));
    assert_eq!(body["data"]["branding"]["allow_user_registration"], true);
    // Tests store an SMTP host and from address, but no public site URL: mailed links cannot go
    // out while mail delivery itself is configured.
    assert_eq!(body["data"]["branding"]["mail_configured"], true);
    assert_eq!(body["data"]["branding"]["mail_links_available"], false);
    assert_eq!(body["data"]["yggdrasil"]["server_name"], "AsterYggdrasil");
    assert_eq!(
        body["data"]["yggdrasil"]["skin_domains"],
        serde_json::json!([".minecraft.net", ".mojang.com"])
    );
    assert_eq!(
        body["data"]["yggdrasil"]["public_base_urls"],
        serde_json::json!([])
    );
    assert_eq!(body["data"]["yggdrasil"]["allow_profile_name_login"], true);
    assert_eq!(body["data"]["yggdrasil"]["allow_skin_upload"], true);
    assert_eq!(body["data"]["yggdrasil"]["allow_cape_upload"], true);
    assert_eq!(
        body["data"]["yggdrasil"]["max_texture_upload_bytes"],
        DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES
    );
    assert_eq!(
        body["data"]["yggdrasil"]["max_texture_pixels"],
        DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS
    );
}

#[actix_web::test]
async fn public_frontend_config_uses_runtime_overrides() {
    let state = common::setup().await;
    crate::common::apply_setting(&state, BRANDING_TITLE.key(), "Block Forge");
    crate::common::apply_setting(
        &state,
        BRANDING_DESCRIPTION.key(),
        "Private Minecraft identity service",
    );
    crate::common::apply_setting(
        &state,
        BRANDING_FAVICON_URL.key(),
        "https://cdn.example.test/favicon.svg",
    );
    crate::common::apply_setting(
        &state,
        BRANDING_WORDMARK_DARK_URL.key(),
        "/brand/wordmark-dark.svg",
    );
    crate::common::apply_setting(
        &state,
        PUBLIC_SITE_URL.key(),
        r#"["https://panel.example.test","https://login.example.test"]"#,
    );
    crate::common::apply_setting(&state, AUTH_ALLOW_USER_REGISTRATION.key(), "false");
    crate::common::apply_setting(&state, YGGDRASIL_SERVER_NAME.key(), "Block Forge Auth");
    crate::common::apply_setting(
        &state,
        YGGDRASIL_SKIN_DOMAINS.key(),
        r#"[".minecraft.net","skins.example.test"]"#,
    );
    crate::common::apply_setting(
        &state,
        YGGDRASIL_PUBLIC_BASE_URL.key(),
        r#"["https://skins.example.test/api"]"#,
    );
    crate::common::apply_setting(&state, YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN.key(), "false");
    crate::common::apply_setting(&state, YGGDRASIL_ALLOW_SKIN_UPLOAD.key(), "false");
    crate::common::apply_setting(&state, YGGDRASIL_ALLOW_CAPE_UPLOAD.key(), "false");
    crate::common::apply_setting(&state, YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.key(), "1234567");
    crate::common::apply_setting(&state, YGGDRASIL_MAX_TEXTURE_PIXELS.key(), "4096");
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/pub/frontend-config")
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["branding"]["title"], "Block Forge");
    assert_eq!(
        body["data"]["branding"]["description"],
        "Private Minecraft identity service"
    );
    assert_eq!(
        body["data"]["branding"]["favicon_url"],
        "https://cdn.example.test/favicon.svg"
    );
    assert_eq!(
        body["data"]["branding"]["wordmark_dark_url"],
        "/brand/wordmark-dark.svg"
    );
    assert_eq!(
        body["data"]["branding"]["site_urls"],
        serde_json::json!(["https://panel.example.test", "https://login.example.test"])
    );
    assert_eq!(body["data"]["branding"]["allow_user_registration"], false);
    assert_eq!(body["data"]["branding"]["mail_configured"], true);
    assert_eq!(body["data"]["branding"]["mail_links_available"], true);
    assert_eq!(body["data"]["yggdrasil"]["server_name"], "Block Forge Auth");
    assert_eq!(
        body["data"]["yggdrasil"]["skin_domains"],
        serde_json::json!([".minecraft.net", ".mojang.com", "skins.example.test"])
    );
    assert_eq!(
        body["data"]["yggdrasil"]["public_base_urls"],
        serde_json::json!(["https://skins.example.test/api"])
    );
    assert_eq!(body["data"]["yggdrasil"]["allow_profile_name_login"], false);
    assert_eq!(body["data"]["yggdrasil"]["allow_skin_upload"], false);
    assert_eq!(body["data"]["yggdrasil"]["allow_cape_upload"], false);
    assert_eq!(
        body["data"]["yggdrasil"]["max_texture_upload_bytes"],
        1_234_567
    );
    assert_eq!(body["data"]["yggdrasil"]["max_texture_pixels"], 4096);
}

#[actix_web::test]
async fn public_frontend_config_exposes_minimum_positive_texture_limits() {
    let state = common::setup().await;
    crate::common::apply_setting(&state, YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.key(), "1");
    crate::common::apply_setting(&state, YGGDRASIL_MAX_TEXTURE_PIXELS.key(), "1");
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/pub/frontend-config")
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["yggdrasil"]["max_texture_upload_bytes"], 1);
    assert_eq!(body["data"]["yggdrasil"]["max_texture_pixels"], 1);
}

#[actix_web::test]
async fn public_frontend_config_falls_back_for_invalid_texture_limits() {
    let state = common::setup().await;
    crate::common::apply_setting(&state, YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.key(), "0");
    crate::common::apply_setting(&state, YGGDRASIL_MAX_TEXTURE_PIXELS.key(), "not-a-number");
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/pub/frontend-config")
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["yggdrasil"]["max_texture_upload_bytes"],
        DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES
    );
    assert_eq!(
        body["data"]["yggdrasil"]["max_texture_pixels"],
        DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS
    );
}
