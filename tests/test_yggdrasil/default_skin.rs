#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    DEFAULT_ALEX_SKIN_HASH, DEFAULT_STEVE_SKIN_HASH, YggLogin, assert_default_skin_metadata,
    assert_default_skin_textures, assert_ygg_error, common, decode_textures_property,
    png_texture_with_color, setup_yggdrasil, texture_hash_from_property, texture_multipart_body,
};
use actix_web::{http::header, test};
use aster_forge_crypto::sha256_hex;
use aster_yggdrasil::db::repository::minecraft_profile_repo;
use aster_yggdrasil::types::yggdrasil::MinecraftTextureModel;
use serde_json::Value;

#[actix_web::test]
async fn yggdrasil_profile_without_skin_gets_embedded_default_skin_property() {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let admin = common::accounts::account_by_identifier(&state, "admin@example.com")
        .await
        .expect("admin should exist");
    let steve_profile = minecraft_profile_repo::create(
        state.writer_db(),
        admin.id(),
        "00000000000000000000000000000000",
        "DefaultSteve",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .expect("fixed Steve profile should create");
    let alex_profile = minecraft_profile_repo::create(
        state.writer_db(),
        admin.id(),
        "00000000000000000000000000000001",
        "DefaultAlex",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .expect("fixed Alex profile should create");

    for (profile, expected_name, expected_hash) in [
        (&steve_profile, "DefaultSteve", DEFAULT_STEVE_SKIN_HASH),
        (&alex_profile, "DefaultAlex", DEFAULT_ALEX_SKIN_HASH),
    ] {
        let req = crate::common::request::get()
            .uri(&format!(
                "/api/yggdrasil/sessionserver/session/minecraft/profile/{}",
                profile.uuid
            ))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let profile_body: Value = test::read_body_json(resp).await;
        let textures = decode_textures_property(&profile_body);
        let actual_hash = assert_default_skin_textures(&textures, &profile.uuid, expected_name);
        assert_eq!(actual_hash, expected_hash);
        assert!(textures["textures"].get("CAPE").is_none());

        let req = crate::common::request::get()
            .uri(&format!(
                "/api/v1/me/minecraft-profiles/{}/textures",
                profile.uuid
            ))
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let items = body["data"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_default_skin_metadata(&items[0], &profile.uuid, expected_name, expected_hash);

        let req = crate::common::request::get()
            .uri(&format!(
                "/api/v1/admin/minecraft-profiles/{}/textures",
                profile.uuid
            ))
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let items = body["data"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_default_skin_metadata(&items[0], &profile.uuid, expected_name, expected_hash);
    }
}

#[actix_web::test]
async fn yggdrasil_existing_skin_is_not_overwritten_by_default_skin() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CustomSkin");
    let login = ygg_login!(&app, "admin@example.com", "custom-skin-client");

    let skin = png_texture_with_color(64, 64, image::Rgba([9, 18, 27, 255]));
    let resp = upload_texture_req!(app, &login.access_token, &profile_id, "skin", None, &skin);
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let skin_hash = texture_hash_from_property(&textures, "SKIN");

    assert_ne!(skin_hash, DEFAULT_STEVE_SKIN_HASH);
    assert_ne!(skin_hash, DEFAULT_ALEX_SKIN_HASH);
    assert_eq!(textures["textures"].as_object().unwrap().len(), 1);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["hash"], skin_hash);
    assert_eq!(items[0]["source"], "bound");
}

#[actix_web::test]
async fn yggdrasil_cape_only_profile_keeps_cape_and_adds_default_skin() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CapeOnly");
    let login = ygg_login!(&app, "admin@example.com", "cape-only-client");

    let cape = png_texture_with_color(64, 32, image::Rgba([44, 55, 66, 255]));
    let resp = upload_texture_req!(app, &login.access_token, &profile_id, "cape", None, &cape);
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let cape_hash = texture_hash_from_property(&textures, "CAPE");
    let default_hash = assert_default_skin_textures(&textures, &profile_id, "CapeOnly");

    assert_ne!(cape_hash, default_hash);
    assert!(textures["textures"]["CAPE"]["url"].as_str().is_some());
    assert_eq!(textures["textures"].as_object().unwrap().len(), 2);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let skin = items
        .iter()
        .find(|item| item["texture_type"] == "skin")
        .expect("default skin metadata should be listed");
    assert_default_skin_metadata(skin, &profile_id, "CapeOnly", default_hash);
    let cape = items
        .iter()
        .find(|item| item["texture_type"] == "cape")
        .expect("cape metadata should be listed");
    assert_eq!(cape["hash"], cape_hash);
    assert_eq!(cape["source"], "bound");
}

#[actix_web::test]
async fn yggdrasil_embedded_default_skin_downloads_and_unknown_hashes_stay_404() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    for hash in [DEFAULT_STEVE_SKIN_HASH, DEFAULT_ALEX_SKIN_HASH] {
        let req = crate::common::request::get()
            .uri(&format!("/api/yggdrasil/textures/{hash}"))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("public, max-age=86400, immutable")
        );
        let etag = resp
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .expect("embedded default skin response should include etag")
            .to_owned();
        let body = test::read_body(resp).await;
        assert_eq!(sha256_hex(&body), hash);
        image::load_from_memory(&body).expect("embedded default skin should decode");

        let req = crate::common::request::get()
            .uri(&format!("/api/yggdrasil/textures/{hash}"))
            .insert_header((header::IF_NONE_MATCH, etag))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 304);
    }

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/not-a-valid-hash")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn yggdrasil_default_skin_property_requires_public_texture_url_configuration() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "NoUrlDefault");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 500, "InternalServerError", "Internal server error.").await;
}
