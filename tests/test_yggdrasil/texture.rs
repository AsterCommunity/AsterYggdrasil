#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, assert_default_skin_textures, assert_ygg_error, audit_entry, common,
    decode_textures_property, png_texture, png_texture_with_color, setup_yggdrasil,
    texture_hash_from_property, texture_multipart_body,
    texture_multipart_body_with_file_content_type, texture_multipart_body_with_name,
    texture_multipart_body_without_file,
};
use actix_web::{http::header, test};
use aster_yggdrasil::config::yggdrasil::{
    YGGDRASIL_MAX_TEXTURE_PIXELS, YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES,
    YGGDRASIL_TEXTURE_PUBLIC_BASE_URL,
};
use aster_yggdrasil::entities::{minecraft_profile_texture, minecraft_texture, wardrobe_item};
use aster_yggdrasil::services::ops::audit;
use base64::Engine;
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde_json::Value;

#[actix_web::test]
async fn yggdrasil_texture_upload_public_read_profile_property_and_delete_flow() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "SkinUser");
    let login = ygg_login!(&app, "admin@example.com", "texture-client");

    let (content_type, body) = texture_multipart_body_with_name(
        Some("slim"),
        Some("  Wardrobe Jacket  "),
        &png_texture(64, 64),
    );
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures_property = profile_body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(textures_property["value"].as_str().unwrap())
        .expect("textures property should be valid base64");
    let textures: Value =
        serde_json::from_slice(&decoded).expect("textures property should be valid json");
    assert_eq!(textures["profileId"], profile_id);
    assert_eq!(textures["profileName"], "SkinUser");
    assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");
    let texture_url = textures["textures"]["SKIN"]["url"].as_str().unwrap();
    assert!(texture_url.starts_with("http://localhost/api/yggdrasil/textures/"));
    let texture_hash = texture_url
        .rsplit('/')
        .next()
        .expect("texture url should end with hash");
    assert_eq!(texture_hash.len(), 64);

    let texture_path = texture_url
        .strip_prefix("http://localhost")
        .expect("test texture URL should use configured public_site_url origin");
    let req = crate::common::request::get().uri(texture_path).to_request();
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
    let body = test::read_body(resp).await;
    assert!(!body.is_empty());

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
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
    assert_default_skin_textures(&textures, &profile_id, "SkinUser");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let upload_entry = audit_entry(&state, audit::AuditAction::MinecraftTextureUpload).await;
    assert_eq!(
        upload_entry.entity_type,
        audit::AuditEntityType::MinecraftTexture
    );
    let upload_details: Value = serde_json::from_str(upload_entry.details.as_ref().unwrap())
        .expect("texture upload details should be json");
    assert_eq!(upload_details["texture_type"], "skin");
    assert_eq!(upload_details["texture_model"], "slim");
    assert_eq!(upload_details["texture_hash"], texture_hash);
    let delete_entry = audit_entry(&state, audit::AuditAction::MinecraftTextureDelete).await;
    assert_eq!(
        delete_entry.entity_type,
        audit::AuditEntityType::MinecraftTexture
    );
    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let audit_body: Value = test::read_body_json(resp).await;
    let delete_presentation = audit_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_texture_delete")
        .and_then(|item| item.get("presentation"))
        .expect("delete audit presentation should exist");
    assert_eq!(
        delete_presentation["detail"]["code"],
        "minecraft_texture_deleted"
    );
}

#[actix_web::test]
async fn yggdrasil_uploaded_texture_property_can_use_public_object_storage_url() {
    let state = setup_yggdrasil().await;
    common::store_setting(
        &state,
        YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.key(),
        "https://cdn.example.test/env/production/textures",
    )
    .await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CdnSkinUser");
    let login = ygg_login!(&app, "admin@example.com", "cdn-texture-client");

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let skin_domains = metadata["skinDomains"]
        .as_array()
        .expect("skinDomains should be an array");
    assert!(
        skin_domains.iter().any(|domain| domain == ".minecraft.net"),
        "metadata should keep default Minecraft skin domains"
    );
    assert!(
        skin_domains.iter().any(|domain| domain == ".mojang.com"),
        "metadata should keep default Mojang skin domains"
    );
    assert!(
        skin_domains
            .iter()
            .any(|domain| domain == "cdn.example.test"),
        "metadata should include the CDN host so authlib-injector accepts uploaded texture URLs"
    );
    assert!(
        !skin_domains
            .iter()
            .any(|domain| domain == "cdn.example.test/env/production/textures"),
        "skinDomains must contain only host rules, not CDN paths"
    );

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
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
    let texture_url = textures["textures"]["SKIN"]["url"].as_str().unwrap();
    let key = texture_url
        .strip_prefix("https://cdn.example.test/env/production/textures/")
        .unwrap();
    let parts = key.split('/').collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], &parts[1][..2]);
    assert_eq!(parts[1].len(), 64);
    assert_eq!(parts[2].strip_suffix(".png").unwrap().len(), 32);
    assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");

    let default_profile_id = create_profile!(&app, &access, "CdnDefaultUser");
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{default_profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let default_textures = decode_textures_property(&profile_body);
    assert!(
        default_textures["textures"]["SKIN"]["url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/api/yggdrasil/textures/")
    );
}

#[actix_web::test]
async fn yggdrasil_profile_textures_require_public_url_configuration() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "MissingUrlSkin");
    let login = ygg_login!(
        &app,
        "admin@example.com",
        "missing-public-url-texture-client"
    );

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
    assert_ygg_error(resp, 500, "InternalServerError", "Internal server error.").await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_invalid_png_dimensions() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "BadSkin");
    let login = ygg_login!(&app, "admin@example.com", "bad-texture-client");

    let (content_type, body) = texture_multipart_body(None, &png_texture(63, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid skin texture dimensions",
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png_texture(22, 17));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid skin texture dimensions",
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/cape"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid cape texture dimensions",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_streams_over_runtime_size_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "LargeSkin");
    let login = ygg_login!(&app, "admin@example.com", "large-texture-client");
    let png = png_texture(64, 64);
    let max_upload_bytes =
        aster_forge_utils::numbers::usize_to_u64(png.len(), "test png size").unwrap() - 1;
    common::store_setting(
        &state,
        YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.key(),
        &max_upload_bytes.to_string(),
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png);
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Texture upload exceeds",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_png_header_over_runtime_pixel_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "BombSkin");
    let login = ygg_login!(&app, "admin@example.com", "pixel-limit-client");
    common::store_setting(
        &state,
        YGGDRASIL_MAX_TEXTURE_PIXELS.key(),
        &(64 * 64 - 1).to_string(),
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "texture dimensions exceed",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_auth_profile_and_multipart_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "EdgeSkin");
    let login = ygg_login!(&app, "admin@example.com", "edge-client");
    let other_profile_id = create_profile!(&app, &access, "OtherSkin");

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Content-Type", content_type.clone()))
        .set_payload(body.clone())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 401, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{other_profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type.clone()))
        .set_payload(body.clone())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        403,
        "ForbiddenOperationException",
        "Profile does not belong",
    )
    .await;

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/elytra"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type.clone()))
        .set_payload(body.clone())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Invalid texture type",
    )
    .await;

    let (text_content_type, text_body) =
        texture_multipart_body_with_file_content_type(None, &png_texture(64, 64), "text/plain");
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", text_content_type))
        .set_payload(text_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Texture file must be image/png",
    )
    .await;

    let (missing_file_content_type, missing_file_body) = texture_multipart_body_without_file();
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", missing_file_content_type))
        .set_payload(missing_file_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Texture upload file is missing",
    )
    .await;

    let (bad_model_content_type, bad_model_body) =
        texture_multipart_body(Some("wide"), &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", bad_model_content_type))
        .set_payload(bad_model_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 400, "IllegalArgumentException", "Invalid skin model").await;

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 401, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::delete()
        .uri("/api/yggdrasil/api/user/profile/not-a-uuid/skin")
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "uuid must be a 32-character unsigned hexadecimal UUID",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_obeys_runtime_upload_switches() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "NoUpload");
    let login = ygg_login!(&app, "admin@example.com", "no-upload-client");

    async fn uploadable_property<S, B>(app: &S, profile_id: &str) -> Option<String>
    where
        S: actix_web::dev::Service<
                actix_http::Request,
                Response = actix_web::dev::ServiceResponse<B>,
                Error = actix_web::Error,
            >,
        B: actix_web::body::MessageBody,
    {
        let req = crate::common::request::get()
            .uri(&format!(
                "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
            ))
            .to_request();
        let resp = test::call_service(app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        body["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|property| property["name"] == "uploadableTextures")
            .and_then(|property| property["value"].as_str())
            .map(str::to_owned)
    }

    assert_eq!(
        uploadable_property(&app, profile_id.as_str())
            .await
            .as_deref(),
        Some("skin,cape")
    );
    common::store_setting(
        &state,
        aster_yggdrasil::config::yggdrasil::YGGDRASIL_ALLOW_SKIN_UPLOAD.key(),
        "false",
    )
    .await;
    assert_eq!(
        uploadable_property(&app, profile_id.as_str())
            .await
            .as_deref(),
        Some("cape")
    );

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        403,
        "ForbiddenOperationException",
        "Texture upload is disabled",
    )
    .await;

    common::store_setting(
        &state,
        aster_yggdrasil::config::yggdrasil::YGGDRASIL_ALLOW_CAPE_UPLOAD.key(),
        "false",
    )
    .await;
    assert_eq!(uploadable_property(&app, profile_id.as_str()).await, None);
}

#[actix_web::test]
async fn yggdrasil_texture_cape_and_reupload_upsert_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CapeUser");
    let login = ygg_login!(&app, "admin@example.com", "cape-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "cape",
        None,
        &png_texture(22, 17)
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    assert_eq!(
        textures["textures"]["CAPE"]["metadata"],
        Value::Null,
        "cape should not emit skin model metadata"
    );
    assert!(textures["textures"]["CAPE"]["url"].as_str().is_some());
    let cape_hash = texture_hash_from_property(&textures, "CAPE").to_string();

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata_body: Value = test::read_body_json(resp).await;
    let cape_metadata = metadata_body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["texture_type"] == "cape")
        .expect("cape metadata should be listed");
    assert_eq!(cape_metadata["hash"], cape_hash);
    assert_eq!(cape_metadata["width"], 64);
    assert_eq!(cape_metadata["height"], 32);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{cape_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body = test::read_body(resp).await;
    let decoded_cape = image::load_from_memory(&body)
        .expect("served cape should decode")
        .to_rgba8();
    assert_eq!(decoded_cape.dimensions(), (64, 32));
    assert_eq!(
        *decoded_cape.get_pixel(0, 0),
        image::Rgba([128, 64, 32, 255])
    );
    assert_eq!(
        *decoded_cape.get_pixel(21, 16),
        image::Rgba([128, 64, 32, 255])
    );
    assert_eq!(*decoded_cape.get_pixel(22, 17), image::Rgba([0, 0, 0, 0]));
    assert_eq!(*decoded_cape.get_pixel(63, 31), image::Rgba([0, 0, 0, 0]));

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "cape",
        None,
        &png_texture(23, 17)
    );
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid cape texture dimensions",
    )
    .await;

    let first_skin = png_texture(64, 32);
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &first_skin
    );
    assert_eq!(resp.status(), 204);
    let first = profile_textures!(app, &profile_id);
    let first_hash = texture_hash_from_property(&first, "SKIN");

    let second_skin = png_texture_with_color(64, 64, image::Rgba([1, 2, 3, 255]));
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &second_skin
    );
    assert_eq!(resp.status(), 204);
    let second = profile_textures!(app, &profile_id);
    let second_hash = texture_hash_from_property(&second, "SKIN");
    assert_ne!(first_hash, second_hash);

    let non_wardrobe_texture_count = minecraft_texture::Entity::find()
        .filter(minecraft_texture::Column::UserId.is_not_null())
        .filter(
            minecraft_texture::Column::Id.not_in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(non_wardrobe_texture_count, 0);
    let wardrobe_texture_count = minecraft_texture::Entity::find()
        .filter(minecraft_texture::Column::UserId.is_not_null())
        .filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(wardrobe_texture_count, 3);
    let profile_texture_count = minecraft_profile_texture::Entity::find()
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(profile_texture_count, 2);

    // The slot moved to the reupload: the previous skin stays collected but
    // loses its binding, so its hash is no longer served.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{first_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/not-a-valid-hash")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/0000000000000000000000000000000000000000000000000000000000000000")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn yggdrasil_shared_texture_blob_cleanup_keeps_referenced_hashes() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "SharedOne");
    let second_profile = create_profile!(app, &access, "SharedTwo");
    let first_login = ygg_login_selected!(app, "shared-one", first_profile.as_str(), "SharedOne");
    let second_login = ygg_login_selected!(app, "shared-two", second_profile.as_str(), "SharedTwo");

    let shared_skin = png_texture_with_color(64, 64, image::Rgba([11, 22, 33, 255]));
    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        None,
        &shared_skin
    );
    assert_eq!(resp.status(), 204);
    let resp = upload_texture_req!(
        app,
        &second_login.access_token,
        &second_profile,
        "skin",
        None,
        &shared_skin
    );
    assert_eq!(resp.status(), 204);

    let first_textures = profile_textures!(app, &first_profile);
    let second_textures = profile_textures!(app, &second_profile);
    let shared_hash = texture_hash_from_property(&first_textures, "SKIN").to_string();
    assert_eq!(
        shared_hash,
        texture_hash_from_property(&second_textures, "SKIN")
    );

    let replacement_skin = png_texture_with_color(64, 64, image::Rgba([44, 55, 66, 255]));
    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        None,
        &replacement_skin
    );
    assert_eq!(resp.status(), 204);
    let first_textures = profile_textures!(app, &first_profile);
    let replacement_hash = texture_hash_from_property(&first_textures, "SKIN").to_string();
    assert_ne!(shared_hash, replacement_hash);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{second_profile}/skin"
        ))
        .insert_header((
            "Authorization",
            format!("Bearer {}", second_login.access_token),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // The second profile's unbind released the shared hash's last binding:
    // the content stays collected but is no longer served.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{replacement_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{first_profile}/skin"
        ))
        .insert_header((
            "Authorization",
            format!("Bearer {}", first_login.access_token),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // With the first profile's skin gone too, the replacement hash has no
    // consumption grant left either.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{replacement_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn yggdrasil_texture_by_hash_judges_binding_and_publication_not_visibility() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "ByteJudge");
    let login = ygg_login!(app, "admin@example.com", "byte-judge-client");

    // Protocol uploads default to Private and bind immediately: the bound
    // private hash serves despite its Private visibility.
    let bound_png = png_texture_with_color(64, 64, image::Rgba([91, 0, 10, 255]));
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &bound_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let bound_hash = texture_hash_from_property(&textures, "SKIN").to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{bound_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("texture response should include etag")
        .to_owned();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{bound_hash}"))
        .insert_header((header::IF_NONE_MATCH, etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);

    // A private texture with no binding and no publication is not served:
    // plain 404 without cacheable headers.
    let unbound_png = png_texture_with_color(64, 64, image::Rgba([92, 0, 11, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &unbound_png);
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let unbound_hash = body["data"]["hash"].as_str().unwrap().to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{unbound_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(
        resp.headers().get(header::CACHE_CONTROL).is_none(),
        "rejected textures must not carry cacheable headers"
    );

    // The judgment runs per request, so unbinding the slot revokes the only
    // grant of the hash that a moment ago served from a warm byte cache.
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{bound_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}
