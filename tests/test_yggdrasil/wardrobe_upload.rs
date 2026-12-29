#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, assert_default_skin_textures, audit_entry, common, decode_textures_property,
    png_texture, png_texture_with_color, setup_yggdrasil, texture_hash_from_property,
    texture_multipart_body, texture_multipart_body_with_file_content_type,
    texture_multipart_body_with_name, texture_multipart_body_with_visibility,
    texture_multipart_body_without_file,
};
use actix_web::{http::header, test};
use aster_yggdrasil::config::yggdrasil::YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES;
use aster_yggdrasil::entities::{
    minecraft_profile_texture, minecraft_texture, texture_blob, wardrobe_item,
};
use aster_yggdrasil::services::ops::audit;
use aster_yggdrasil::texture_storage::TextureStore;
use aster_yggdrasil_texture_storage::{ObjectBlobMetadata, TextureStoreError, TextureStoreResult};
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde_json::Value;
use std::{path::Path, sync::Arc};
use tokio::io::AsyncRead;

struct FailingObjectStorage;

#[async_trait::async_trait]
impl TextureStore for FailingObjectStorage {
    fn backend_name(&self) -> &'static str {
        "failing"
    }

    async fn put_file(&self, _storage_key: &str, _local_path: &Path) -> TextureStoreResult<String> {
        Err(TextureStoreError::backend(
            "S3 object upload failed: endpoint=https://s3.internal, bucket=private, source=connection refused",
        ))
    }

    async fn get_stream(
        &self,
        _storage_key: &str,
    ) -> TextureStoreResult<Box<dyn AsyncRead + Unpin + Send>> {
        Err(TextureStoreError::backend("failing test storage"))
    }

    async fn delete(&self, _storage_key: &str) -> TextureStoreResult<()> {
        Ok(())
    }

    async fn exists(&self, _storage_key: &str) -> TextureStoreResult<bool> {
        Ok(false)
    }

    async fn metadata(&self, _storage_key: &str) -> TextureStoreResult<ObjectBlobMetadata> {
        Err(TextureStoreError::backend("failing test storage"))
    }

    async fn list_keys(&self, _prefix: &str) -> TextureStoreResult<Vec<String>> {
        Ok(Vec::new())
    }
}

#[actix_web::test]
async fn yggdrasil_launcher_upload_registers_and_deduplicates_wardrobe_textures() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "LauncherWardOne");
    let second_profile = create_profile!(app, &access, "LauncherWardTwo");
    let first_login = ygg_login_selected!(
        app,
        "launcher-ward-one",
        first_profile.as_str(),
        "LauncherWardOne"
    );
    let second_login = ygg_login_selected!(
        app,
        "launcher-ward-two",
        second_profile.as_str(),
        "LauncherWardTwo"
    );
    let skin = png_texture_with_color(64, 64, image::Rgba([91, 92, 93, 255]));

    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        Some("slim"),
        &skin
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let wardrobe_id = items[0]["id"].as_i64().unwrap();
    let wardrobe_hash = items[0]["hash"].as_str().unwrap().to_string();
    assert_eq!(items[0]["texture_type"], "skin");
    assert_eq!(items[0]["texture_model"], "slim");

    let resp = upload_texture_req!(
        app,
        &second_login.access_token,
        &second_profile,
        "skin",
        Some("slim"),
        &skin
    );
    assert_eq!(resp.status(), 204);
    let second_textures = profile_textures!(app, &second_profile);
    assert_eq!(
        texture_hash_from_property(&second_textures, "SKIN"),
        wardrobe_hash
    );
    assert_eq!(
        second_textures["textures"]["SKIN"]["metadata"]["model"],
        "slim"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], wardrobe_id);

    let texture_rows = minecraft_texture::Entity::find()
        .filter(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .and_where(texture_blob::Column::Hash.eq(&wardrobe_hash))
                    .to_owned(),
            ),
        )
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
    assert_eq!(texture_rows, 1);
    let binding_count = minecraft_profile_texture::Entity::find()
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(binding_count, 2);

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

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{wardrobe_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/wardrobe/textures/{wardrobe_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{second_profile}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&body);
    assert_default_skin_textures(&textures, &second_profile, "LauncherWardTwo");
}

#[actix_web::test]
async fn launcher_upload_wardrobe_dedupe_keeps_model_and_user_boundaries() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let admin_profile = create_profile!(app, &admin_access, "BoundaryAdmin");
    let admin_login = ygg_login!(app, "admin@example.com", "boundary-admin");

    let user_access = register_user!(
        app,
        "boundary-user",
        "boundary-user@example.com",
        "password1234"
    );
    let user_profile = create_profile!(app, &user_access, "BoundaryUser");
    let user_login = ygg_login!(app, "boundary-user@example.com", "boundary-user");

    let skin = png_texture_with_color(64, 64, image::Rgba([12, 34, 56, 255]));
    for model in [Some("default"), Some("slim")] {
        let resp = upload_texture_req!(
            app,
            &admin_login.access_token,
            &admin_profile,
            "skin",
            model,
            &skin
        );
        assert_eq!(resp.status(), 204);
    }
    let resp = upload_texture_req!(
        app,
        &user_login.access_token,
        &user_profile,
        "skin",
        Some("default"),
        &skin
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_body: Value = test::read_body_json(resp).await;
    let admin_items = admin_body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_items.len(), 2);
    assert!(
        admin_items
            .iter()
            .any(|item| item["texture_model"] == "default")
    );
    assert!(
        admin_items
            .iter()
            .any(|item| item["texture_model"] == "slim")
    );
    let shared_hash = admin_items[0]["hash"].as_str().unwrap().to_string();
    assert!(admin_items.iter().all(|item| item["hash"] == shared_hash));

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures?limit=1")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let cursor_page_body: Value = test::read_body_json(resp).await;
    let first_cursor_items = cursor_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(first_cursor_items.len(), 1);
    let first_cursor_id = first_cursor_items[0]["id"].as_i64().unwrap();
    let cursor = &cursor_page_body["data"]["next_cursor"];
    assert!(
        cursor.is_object(),
        "first cursor page should expose next_cursor"
    );
    let cursor_value = cursor["value"].as_str().unwrap();
    let cursor_id = cursor["id"].as_i64().unwrap();

    let cursor_uri = format!(
        "/api/v1/me/wardrobe/textures?limit=1&after_updated_at={}&after_id={}",
        urlencoding::encode(cursor_value),
        cursor_id
    );
    let req = crate::common::request::get()
        .uri(&cursor_uri)
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let second_cursor_page_body: Value = test::read_body_json(resp).await;
    let second_cursor_items = second_cursor_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(second_cursor_items.len(), 1);
    assert_ne!(
        second_cursor_items[0]["id"].as_i64().unwrap(),
        first_cursor_id
    );
    assert!(second_cursor_page_body["data"]["next_cursor"].is_null());

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let user_body: Value = test::read_body_json(resp).await;
    let user_items = user_body["data"]["items"].as_array().unwrap();
    assert_eq!(user_items.len(), 1);
    assert_eq!(user_items[0]["hash"], shared_hash);
    assert_eq!(user_items[0]["texture_model"], "default");

    let all_wardrobe_rows = minecraft_texture::Entity::find()
        .filter(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .and_where(texture_blob::Column::Hash.eq(&shared_hash))
                    .to_owned(),
            ),
        )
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
    assert_eq!(all_wardrobe_rows, 3);
}

#[actix_web::test]
async fn wardrobe_texture_upload_name_falls_back_when_missing_or_blank() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let unnamed_skin = png_texture_with_color(64, 64, image::Rgba([121, 33, 44, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &unnamed_skin);
    assert_eq!(resp.status(), 200);
    let unnamed_body: Value = test::read_body_json(resp).await;
    let unnamed_hash = unnamed_body["data"]["hash"].as_str().unwrap();
    assert_eq!(unnamed_body["data"]["display_name"], Value::Null);
    assert_eq!(unnamed_body["data"]["name"], &unnamed_hash[..16]);

    let blank_named_skin = png_texture_with_color(64, 64, image::Rgba([122, 34, 45, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("   "), &blank_named_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let blank_body: Value = test::read_body_json(resp).await;
    let blank_hash = blank_body["data"]["hash"].as_str().unwrap();
    assert_eq!(blank_body["data"]["display_name"], Value::Null);
    assert_eq!(blank_body["data"]["name"], &blank_hash[..16]);
}

#[actix_web::test]
async fn wardrobe_upload_can_be_bound_and_unbound_from_profile_later() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "WardrobeUser");

    let (content_type, body) = texture_multipart_body_with_name(
        Some("slim"),
        Some("Wardrobe Jacket"),
        &png_texture(64, 64),
    );
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let wardrobe_texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let wardrobe_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(upload_body["data"]["name"], "Wardrobe Jacket");
    assert_eq!(upload_body["data"]["display_name"], "Wardrobe Jacket");
    assert_eq!(upload_body["data"]["texture_type"], "skin");
    assert_eq!(upload_body["data"]["texture_model"], "slim");

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(list_body["data"]["items"][0]["id"], wardrobe_texture_id);

    // Private and not yet bound: the byte route refuses the hash until the
    // wardrobe texture is bound to the profile below.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{wardrobe_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);
    assert_default_skin_textures(&textures, &profile_id, "WardrobeUser");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": wardrobe_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let bind_body: Value = test::read_body_json(resp).await;
    let binding_id = bind_body["data"]["id"].as_i64().unwrap();
    assert!(binding_id > 0);
    assert_eq!(bind_body["data"]["texture_id"], wardrobe_texture_id);
    assert_eq!(bind_body["data"]["name"], "Wardrobe Jacket");
    assert_eq!(bind_body["data"]["display_name"], "Wardrobe Jacket");
    assert_eq!(bind_body["data"]["hash"], wardrobe_hash);
    assert_eq!(bind_body["data"]["profile_uuid"], profile_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_textures_body: Value = test::read_body_json(resp).await;
    let admin_items = admin_textures_body["data"].as_array().unwrap();
    assert_eq!(admin_items.len(), 1);
    assert_eq!(admin_items[0]["id"], binding_id);
    assert_eq!(admin_items[0]["texture_id"], wardrobe_texture_id);
    assert_eq!(admin_items[0]["name"], "Wardrobe Jacket");
    assert_eq!(admin_items[0]["display_name"], "Wardrobe Jacket");

    let textures = profile_textures!(app, &profile_id);
    assert_eq!(texture_hash_from_property(&textures, "SKIN"), wardrobe_hash);
    assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let bind_entry = audit_entry(&state, audit::AuditAction::MinecraftTextureBind).await;
    assert_eq!(
        bind_entry.entity_type,
        audit::AuditEntityType::MinecraftTexture
    );
    assert_eq!(bind_entry.entity_name.as_deref(), Some("WardrobeUser"));
    let bind_details: Value = serde_json::from_str(bind_entry.details.as_ref().unwrap())
        .expect("texture bind details should be json");
    assert_eq!(bind_details["profile_uuid"], profile_id);
    assert_eq!(bind_details["profile_name"], "WardrobeUser");
    assert_eq!(bind_details["texture_type"], "skin");
    assert_eq!(bind_details["texture_model"], "slim");
    assert_eq!(bind_details["texture_hash"], wardrobe_hash);
    assert_eq!(bind_details["width"], 64);
    assert_eq!(bind_details["height"], 64);
    assert!(bind_details["file_size"].as_i64().unwrap() > 0);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let audit_body: Value = test::read_body_json(resp).await;
    let bind_presentation = audit_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_texture_bind")
        .and_then(|item| item.get("presentation"))
        .expect("bind audit presentation should exist");
    assert_eq!(
        bind_presentation["summary"]["code"],
        "minecraft_texture_bind"
    );
    assert_eq!(
        bind_presentation["detail"]["code"],
        "minecraft_texture_bound"
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{wardrobe_texture_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["items"].as_array().unwrap().len(), 0);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);
    assert_default_skin_textures(&textures, &profile_id, "WardrobeUser");

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{wardrobe_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let replacement_skin = png_texture_with_color(64, 64, image::Rgba([22, 33, 44, 255]));
    let resp =
        upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &replacement_skin);
    assert_eq!(resp.status(), 200);
    let replacement_body: Value = test::read_body_json(resp).await;
    let replacement_id = replacement_body["data"]["id"].as_i64().unwrap();
    let replacement_hash = replacement_body["data"]["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": replacement_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let replacement_bind_body: Value = test::read_body_json(resp).await;
    let replacement_binding_id = replacement_bind_body["data"]["id"].as_i64().unwrap();
    assert!(replacement_binding_id > binding_id);
    assert_eq!(replacement_bind_body["data"]["texture_id"], replacement_id);
    assert_eq!(replacement_bind_body["data"]["display_name"], Value::Null);
    assert_eq!(
        replacement_bind_body["data"]["name"],
        replacement_hash[..16],
        "metadata name should fall back to hash prefix when display_name is absent"
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // The unbind released the slot's binding, and with it the hash's last
    // consumption grant: the texture stays collected but is no longer served.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{replacement_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn wardrobe_upload_drains_unknown_multipart_fields() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    // The legacy `visibility` form field (and any other unknown field) is
    // drained instead of rejecting the upload; the PNG itself is stored.
    let skin = png_texture_with_color(64, 64, image::Rgba([66, 77, 88, 255]));
    let (content_type, body) =
        texture_multipart_body_with_visibility(Some("default"), Some("public"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let (content_type, body) = texture_multipart_body_with_visibility(
        Some("default"),
        Some("friends-only"),
        &png_texture(64, 64),
    );
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn wardrobe_upload_rejects_streams_over_runtime_size_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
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
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.invalid_dimensions");
}

#[actix_web::test]
async fn wardrobe_upload_storage_errors_hide_internal_details() {
    let mut state = setup_yggdrasil().await;
    state.texture_storage = Arc::new(FailingObjectStorage);
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let resp =
        upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &png_texture(64, 64));
    assert_eq!(resp.status(), 500);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.storage_failed");

    let response_text = body.to_string();
    for hidden in [
        "S3",
        "s3.internal",
        "bucket",
        "private",
        "connection refused",
    ] {
        assert!(
            !response_text.contains(hidden),
            "storage response must not expose internal detail {hidden:?}: {response_text}"
        );
    }
}

#[actix_web::test]
async fn wardrobe_texture_api_rejects_invalid_upload_and_auth_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "WardrobeEdges");

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = crate::common::request::delete()
        .uri("/api/v1/me/wardrobe/textures/1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/elytra")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let (content_type, body) = texture_multipart_body(None, &png_texture(63, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let (content_type, body) = texture_multipart_body_without_file();
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let (content_type, body) =
        texture_multipart_body_with_file_content_type(None, &png_texture(64, 64), "text/plain");
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::delete()
        .uri("/api/v1/me/wardrobe/textures/-1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::delete()
        .uri("/api/v1/me/wardrobe/textures/999999")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": 0 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.not_found");

    let user_access = register_user!(
        app,
        "wardrobe-delete",
        "wardrobe-delete-user@example.com",
        "password1234"
    );
    let user_skin = png_texture_with_color(64, 64, image::Rgba([9, 10, 11, 255]));
    let resp = upload_wardrobe_texture_req!(app, &user_access, "skin", None, &user_skin);
    assert_eq!(resp.status(), 200);
    let user_upload_body: Value = test::read_body_json(resp).await;
    let user_texture_id = user_upload_body["data"]["id"].as_i64().unwrap();
    let user_texture_hash = user_upload_body["data"]["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/wardrobe/textures/{user_texture_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    // The user's texture is private and unbound: the byte route refuses the
    // hash to everyone, including the admin.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{user_texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/wardrobe/textures/{user_texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{user_texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/wardrobe/textures/{user_texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn wardrobe_texture_binding_enforces_owner_profile_and_type_boundaries() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let admin_profile = create_profile!(&app, &admin_access, "OwnerSkin");
    let user_access = register_user!(
        app,
        "wardrobe-user",
        "wardrobe-user@example.com",
        "password1234"
    );
    let user_profile = create_profile!(&app, &user_access, "OtherOwner");

    let resp = upload_wardrobe_texture_req!(
        app,
        &user_access,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 200);
    let user_upload_body: Value = test::read_body_json(resp).await;
    let other_user_texture_id = user_upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{admin_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": other_user_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let resp = upload_wardrobe_texture_req!(
        app,
        &admin_access,
        "cape",
        Some("slim"),
        &png_texture(22, 17)
    );
    assert_eq!(resp.status(), 200);
    let admin_cape_body: Value = test::read_body_json(resp).await;
    let admin_cape_id = admin_cape_body["data"]["id"].as_i64().unwrap();
    assert_eq!(admin_cape_body["data"]["texture_model"], "default");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{admin_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": admin_cape_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{user_profile}/textures/cape"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": admin_cape_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{admin_profile}/textures/elytra"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": admin_cape_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}
