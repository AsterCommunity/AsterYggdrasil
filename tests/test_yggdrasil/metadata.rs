#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, common, decode_textures_property, png_texture, setup_yggdrasil,
    texture_multipart_body,
};
use actix_web::{http::header, test};
use aster_yggdrasil::config::auth_runtime::AUTH_ALLOW_USER_REGISTRATION;
use aster_yggdrasil::config::yggdrasil::{
    YGGDRASIL_ENABLE_MOJANG_ANTI_FEATURES, YGGDRASIL_ENABLE_PROFILE_KEY,
    YGGDRASIL_IMPLEMENTATION_NAME, YGGDRASIL_PROFILE_NAME_POLICY, YGGDRASIL_PUBLIC_BASE_URL,
};
use serde_json::Value;

#[actix_web::test]
async fn yggdrasil_metadata_capability_flags_follow_runtime_config() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.enable_profile_key"], true);
    assert_eq!(
        metadata["meta"]["feature.enable_mojang_anti_features"],
        true
    );
    assert_eq!(metadata["meta"]["feature.username_check"], true);
    assert!(
        metadata["meta"].get("feature").is_none(),
        "authlib-injector expects dotted feature keys in meta, not nested feature objects"
    );

    for key in [
        YGGDRASIL_ENABLE_PROFILE_KEY.key(),
        YGGDRASIL_ENABLE_MOJANG_ANTI_FEATURES.key(),
    ] {
        common::store_setting(&state, key, "false").await;
    }

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.enable_profile_key"], false);
    assert_eq!(
        metadata["meta"]["feature.enable_mojang_anti_features"],
        false
    );
    assert_eq!(metadata["meta"]["feature.username_check"], true);

    assert_minecraft_services_not_found!(
        app,
        post,
        "/api/yggdrasil/minecraftservices/player/certificates",
        "/player/certificates"
    );
    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/privileges",
        "/privileges"
    );
    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/player/attributes",
        "/player/attributes"
    );
    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/privacy/blocklist",
        "/privacy/blocklist"
    );
}

/// `meta.implementationVersion` is the fixed implementation identifier, not the crate version, and
/// `meta.implementationName` comes from `yggdrasil_implementation_name` (default unchanged).
#[actix_web::test]
async fn yggdrasil_metadata_implementation_version_is_fixed_and_name_is_configured() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["implementationVersion"], "1.0.0");
    assert_eq!(metadata["meta"]["implementationName"], "AsterYggdrasil");

    common::store_setting(&state, YGGDRASIL_IMPLEMENTATION_NAME.key(), "Seed Auth").await;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["implementationName"], "Seed Auth");
    assert_eq!(metadata["meta"]["implementationVersion"], "1.0.0");
}

#[actix_web::test]
async fn yggdrasil_metadata_username_check_follows_profile_name_policy() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.username_check"], true);

    common::store_setting(&state, YGGDRASIL_PROFILE_NAME_POLICY.key(), "unicode").await;
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.username_check"], false);

    common::store_setting(&state, YGGDRASIL_PROFILE_NAME_POLICY.key(), "minecraft").await;
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.username_check"], true);
}

#[actix_web::test]
async fn yggdrasil_metadata_links_respect_registration_policy() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["links"]["homepage"], "http://localhost/");
    assert_eq!(
        metadata["meta"]["links"]["register"],
        "http://localhost/app/register"
    );

    common::store_setting(&state, AUTH_ALLOW_USER_REGISTRATION.key(), "false").await;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["links"]["homepage"], "http://localhost/");
    assert!(
        metadata["meta"]["links"].get("register").is_none(),
        "metadata must not advertise a closed registration entrypoint"
    );
}

#[actix_web::test]
async fn yggdrasil_unmatched_routes_use_minecraft_services_not_found_shape() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/asds",
        "/asds"
    );
    assert_minecraft_services_not_found!(app, get, "/api/yggdrasil/asds", "/asds");
}

#[actix_web::test]
async fn yggdrasil_dto_validation_uses_protocol_error_shape() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": "   "
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], "IllegalArgumentException");
    assert!(
        body["errorMessage"]
            .as_str()
            .unwrap()
            .contains("value cannot be empty")
    );
    assert!(body["code"].is_null());
}

#[actix_web::test]
async fn yggdrasil_api_root_lives_under_subpath_and_frontend_keeps_root() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    for uri in ["/api/yggdrasil", "/api/yggdrasil/"] {
        let req = crate::common::request::get().uri(uri).to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-cache, no-store, must-revalidate")
        );
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["meta"]["implementationName"], "AsterYggdrasil");
        assert!(body["skinDomains"].as_array().is_some());
    }

    let req = crate::common::request::get().uri("/").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("x-authlib-injector-api-location")
            .and_then(|value| value.to_str().ok()),
        Some("/api/yggdrasil/")
    );
    assert!(
        resp.headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/html"))
    );
}

#[actix_web::test]
async fn yggdrasil_invalid_public_base_urls_are_refused_and_textures_use_the_public_site_url() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    // The typed setting refuses invalid entries when it is written, so the texture URLs keep
    // using the public site URL.
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_PUBLIC_BASE_URL.key()
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({
            "value": ["ftp://invalid.example.test", "not-a-url", ""]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.validation_failed");

    let profile_id = create_profile!(&app, &access, "RelativeSkin");
    let login = ygg_login!(&app, "admin@example.com", "relative-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);

    assert!(
        textures["textures"]["SKIN"]["url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/api/yggdrasil/textures/")
    );
}
