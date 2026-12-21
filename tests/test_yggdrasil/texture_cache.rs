#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, assert_default_skin_textures, common, decode_textures_property,
    png_texture_with_color, setup_yggdrasil_with_isolated_storage,
    setup_yggdrasil_with_memory_cache, texture_hash_from_property, texture_multipart_body,
};
use actix_web::{http::header, test};
use aster_forge_crypto::sha256_hex;
use serde_json::Value;

#[actix_web::test]
async fn yggdrasil_profile_property_cache_refreshes_after_texture_upload_and_delete() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CacheSkin");
    let login = ygg_login!(&app, "admin@example.com", "cache-skin-client");

    let initial_textures = profile_textures!(app, &profile_id);
    let default_hash = assert_default_skin_textures(&initial_textures, &profile_id, "CacheSkin");

    let skin = png_texture_with_color(64, 64, image::Rgba([123, 45, 67, 255]));
    let resp = upload_texture_req!(app, &login.access_token, &profile_id, "skin", None, &skin);
    assert_eq!(resp.status(), 204);
    let uploaded_hash = sha256_hex(&skin);
    assert_ne!(uploaded_hash, default_hash);

    let uploaded_textures = profile_textures!(app, &profile_id);
    assert_eq!(
        texture_hash_from_property(&uploaded_textures, "SKIN"),
        uploaded_hash
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let deleted_textures = profile_textures!(app, &profile_id);
    let restored_default_hash =
        assert_default_skin_textures(&deleted_textures, &profile_id, "CacheSkin");
    assert_eq!(restored_default_hash, default_hash);
}

#[actix_web::test]
async fn yggdrasil_profile_property_cache_refreshes_after_bound_wardrobe_model_update() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CacheModel");

    let skin = png_texture_with_color(64, 64, image::Rgba([41, 42, 43, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("slim"), &skin);
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let wardrobe_texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let wardrobe_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": wardrobe_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let cached_textures = profile_textures!(app, &profile_id);
    assert_eq!(
        texture_hash_from_property(&cached_textures, "SKIN"),
        wardrobe_hash
    );
    assert_eq!(
        cached_textures["textures"]["SKIN"]["metadata"]["model"],
        "slim"
    );

    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{wardrobe_texture_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_model": "default" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let refreshed_textures = profile_textures!(app, &profile_id);
    assert_eq!(
        texture_hash_from_property(&refreshed_textures, "SKIN"),
        wardrobe_hash
    );
    assert!(
        refreshed_textures["textures"]["SKIN"]
            .get("metadata")
            .is_none()
            || refreshed_textures["textures"]["SKIN"]["metadata"].is_null(),
        "default skin model should not retain stale slim metadata"
    );
}

#[actix_web::test]
async fn texture_preview_responses_support_etag_revalidation() {
    // Isolated storage: concurrent test processes share nothing, so a 202
    // cold-cache start is deterministic without touching shared preview
    // objects that other processes may be reading.
    let (state, _storage_guard) = setup_yggdrasil_with_isolated_storage().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "PreviewCache");
    let login = ygg_login!(&app, "admin@example.com", "preview-cache-client");

    let skin = png_texture_with_color(64, 64, image::Rgba([12, 34, 56, 255]));
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &skin
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let preview_url = body["data"][0]["preview_url"]
        .as_str()
        .expect("skin metadata should include preview url")
        .to_string();
    assert!(preview_url.starts_with("/api/v1/pub/texture-previews/"));

    // Cold cache: the preview generation is enqueued and the endpoint answers
    // 202 with Retry-After; the worker-side dispatch renders it.
    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);
    assert_eq!(
        resp.headers()
            .get("Retry-After")
            .and_then(|value| value.to_str().ok()),
        Some("2")
    );

    assert_eq!(
        common::run_due_tasks(&state).await,
        1,
        "the preview task should run"
    );

    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400, immutable")
    );
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("texture preview response should include etag")
        .to_owned();
    let bytes = test::read_body(resp).await;
    image::load_from_memory(&bytes).expect("texture preview should decode as png");

    let req = crate::common::request::get()
        .uri(&preview_url)
        .insert_header((header::IF_NONE_MATCH, etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400, immutable")
    );
}

#[actix_web::test]
async fn yggdrasil_texture_blob_cache_invalidates_after_wardrobe_delete() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let skin = png_texture_with_color(64, 64, image::Rgba([91, 92, 93, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &skin);
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let texture_id = body["data"]["id"].as_i64().unwrap();
    let texture_hash = body["data"]["hash"].as_str().unwrap().to_string();

    // Bind first: an unbound private hash would be refused outright, and this
    // test pins the serving-to-gone transition of a worn texture.
    let profile_id = create_profile!(app, &access, "CacheDelWearer");
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(sha256_hex(&test::read_body(resp).await), texture_hash);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn texture_preview_by_hash_follows_the_serving_judgment() {
    // Isolated storage, as in `texture_preview_responses_support_etag_revalidation`:
    // preview objects are shared by hash across processes, so the 202
    // cold-cache start must not see an object another process wrote.
    let (state, _storage_guard) = setup_yggdrasil_with_isolated_storage().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "prevpub",
        "preview-publisher@example.com",
        "password1234"
    );

    let resp = upload_wardrobe_texture_req!(
        app,
        &publisher_access,
        "skin",
        Some("default"),
        &png_texture_with_color(64, 64, image::Rgba([94, 0, 13, 255]))
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let texture_id = body["data"]["id"].as_i64().unwrap();
    let hash = body["data"]["hash"].as_str().unwrap().to_string();
    let preview_url = aster_yggdrasil::services::texture::current_texture_preview_url(
        state.runtime_config(),
        &hash,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureType::Skin,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
    )
    .expect("skin hash must map to a preview url");

    // Private and unbound: no preview is generated or served.
    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    // Publication grants consumption: the preview flow runs end to end.
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let round_id = body["data"]["library_round_id"].as_i64().unwrap();
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "publish for preview" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202, "cache miss must enqueue the render");
    assert_eq!(common::run_due_tasks(&state).await, 1);
    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body = test::read_body(resp).await;
    assert!(body.starts_with(b"\x89PNG"), "preview must be a PNG");
}

/// Two players bind the same image under different skin models; each panel
/// URL carries its own model's file name. The public preview route must
/// resolve both — the model comes from the requested file name, not from an
/// arbitrary row's model column (review 2026-12-21 m6).
#[actix_web::test]
async fn texture_preview_by_hash_resolves_every_model_of_a_shared_hash() {
    let (state, _storage_guard) = setup_yggdrasil_with_isolated_storage().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let classic_access = register_user!(app, "m6classic", "m6-classic@example.com", "password1234");
    let slim_access = register_user!(app, "m6slim", "m6-slim@example.com", "lhvqkilp3304");

    // The same bytes uploaded twice: one logical hash, two rows with
    // different models.
    let skin = png_texture_with_color(64, 64, image::Rgba([94, 0, 13, 255]));
    let hash = sha256_hex(&skin);
    let mut round_ids = Vec::new();
    for (access, model) in [
        (&classic_access, Some("default")),
        (&slim_access, Some("slim")),
    ] {
        let resp = upload_wardrobe_texture_req!(app, access, "skin", model, &skin);
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["data"]["hash"].as_str().unwrap(), hash);
        let texture_id = body["data"]["id"].as_i64().unwrap();
        let req = common::request::post()
            .uri(&format!(
                "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
            ))
            .insert_header(common::bearer_header(access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        round_ids.push(body["data"]["library_round_id"].as_i64().unwrap());
    }
    for round_id in &round_ids {
        let resp = common::request::post()
            .uri(&format!(
                "/api/v1/admin/texture-library/rounds/{round_id}/approve"
            ))
            .insert_header(common::bearer_header(&admin_access))
            .set_json(serde_json::json!({ "review_note": "shared hash preview" }))
            .to_request();
        let resp = test::call_service(&app, resp).await;
        assert_eq!(resp.status(), 200);
    }

    for model in [
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Slim,
    ] {
        let preview_url = aster_yggdrasil::services::texture::current_texture_preview_url(
            state.runtime_config(),
            &hash,
            aster_yggdrasil::types::yggdrasil::MinecraftTextureType::Skin,
            model,
        )
        .expect("each model maps to a preview url");
        let resp =
            test::call_service(&app, common::request::get().uri(&preview_url).to_request()).await;
        assert_eq!(resp.status(), 202, "model {model:?} enqueues its variant");
    }
    assert_eq!(common::run_due_tasks(&state).await, 2);
    for model in [
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Slim,
    ] {
        let preview_url = aster_yggdrasil::services::texture::current_texture_preview_url(
            state.runtime_config(),
            &hash,
            aster_yggdrasil::types::yggdrasil::MinecraftTextureType::Skin,
            model,
        )
        .expect("each model maps to a preview url");
        let resp =
            test::call_service(&app, common::request::get().uri(&preview_url).to_request()).await;
        assert_eq!(resp.status(), 200, "model {model:?} must serve");
        let body = test::read_body(resp).await;
        assert!(body.starts_with(b"\x89PNG"), "preview must be a PNG");
    }
}
