#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, assert_default_skin_metadata, assert_ygg_error, audit_entry, common,
    decode_textures_property, expected_default_skin_hash, png_texture, png_texture_with_color,
    setup_yggdrasil, texture_hash_from_property, texture_multipart_body,
    texture_multipart_body_with_name,
};
use actix_web::test;
use aster_yggdrasil::entities::{minecraft_texture, texture_blob};
use aster_yggdrasil::services::ops::audit;
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde_json::Value;

#[actix_web::test]
async fn minecraft_texture_metadata_apis_list_current_user_and_admin_views() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "MetaSkin");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let default_body: Value = test::read_body_json(resp).await;
    let default_items = default_body["data"]
        .as_array()
        .expect("default texture metadata should be an array");
    assert_eq!(default_items.len(), 1);
    assert_eq!(default_items[0]["id"], 0);
    assert_eq!(default_items[0]["texture_id"], 0);
    assert_eq!(default_items[0]["name"], "Default skin");
    assert_eq!(default_items[0]["display_name"], Value::Null);
    assert_eq!(default_items[0]["source"], "default");
    assert_eq!(default_items[0]["texture_type"], "skin");

    let (content_type, body) = texture_multipart_body_with_name(
        Some("slim"),
        Some("  Metadata Skin  "),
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
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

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
    assert_eq!(bind_body["data"]["name"], "Metadata Skin");
    assert_eq!(bind_body["data"]["display_name"], "Metadata Skin");

    let textures = profile_textures!(app, &profile_id);
    assert_eq!(texture_hash_from_property(&textures, "SKIN"), texture_hash);

    for uri in [
        format!("/api/v1/me/minecraft-profiles/{profile_id}/textures"),
        format!("/api/v1/admin/minecraft-profiles/{profile_id}/textures"),
    ] {
        let req = crate::common::request::get()
            .uri(&uri)
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let items = body["data"]
            .as_array()
            .expect("textures should be an array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], binding_id);
        assert_eq!(items[0]["texture_id"], wardrobe_texture_id);
        assert_eq!(items[0]["name"], "Metadata Skin");
        assert_eq!(items[0]["display_name"], "Metadata Skin");
        assert_eq!(items[0]["profile_uuid"], profile_id);
        assert_eq!(items[0]["profile_name"], "MetaSkin");
        assert_eq!(items[0]["hash"], texture_hash);
        assert_eq!(items[0]["texture_type"], "skin");
        assert_eq!(items[0]["texture_model"], "slim");
        assert_eq!(items[0]["width"], 64);
        assert_eq!(items[0]["height"], 64);
        assert_eq!(items[0]["mime_type"], "image/png");
        assert!(items[0]["file_size"].as_i64().unwrap() > 0);
        assert_eq!(
            items[0]["url"].as_str().unwrap(),
            format!("/api/v1/texture-images/{texture_hash}")
        );
        assert!(items[0]["created_at"].as_str().is_some());
        assert!(items[0]["updated_at"].as_str().is_some());
    }

    let resp =
        upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &png_texture(64, 64));
    assert_eq!(resp.status(), 200);
    let unnamed_body: Value = test::read_body_json(resp).await;
    let unnamed_texture_id = unnamed_body["data"]["id"].as_i64().unwrap();
    let unnamed_hash = unnamed_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(unnamed_body["data"]["display_name"], Value::Null);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": unnamed_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let unnamed_bind_body: Value = test::read_body_json(resp).await;
    assert_eq!(unnamed_bind_body["data"]["id"], binding_id);
    assert_eq!(unnamed_bind_body["data"]["texture_id"], unnamed_texture_id);
    assert_eq!(unnamed_bind_body["data"]["display_name"], Value::Null);
    assert_eq!(unnamed_bind_body["data"]["name"], unnamed_hash[..16]);

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles/not-a-uuid/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles/not-a-uuid/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn admin_minecraft_profiles_can_be_listed_filtered_and_deleted() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let alpha = create_profile!(app, &access, "AdminAlpha");
    let beta = create_profile!(app, &access, "AdminBeta");
    let login = ygg_login_selected!(app, "admin-profile-delete", beta.as_str(), "AdminBeta");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let user_id = body["data"]["id"].as_i64().unwrap();

    for uri in [
        "/api/v1/admin/minecraft-profiles?query=alpha".to_string(),
        "/api/v1/admin/minecraft-profiles?name=AdminAlpha".to_string(),
        format!("/api/v1/admin/minecraft-profiles?uuid={alpha}"),
        format!("/api/v1/admin/minecraft-profiles?user_id={user_id}&limit=1"),
    ] {
        let req = crate::common::request::get()
            .uri(&uri)
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        assert!(body["data"]["total"].as_u64().unwrap() >= 1);
        assert!(body["data"]["limit"].as_u64().unwrap() >= 1);
        assert!(
            body["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["uuid"] == alpha
                    && item["name"] == "AdminAlpha"
                    && item["user_id"] == user_id
                    && item.get("texture_model").is_none()
                    && item.get("uploadable_textures").is_none())
        );
    }

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles?limit=1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first_page_body: Value = test::read_body_json(resp).await;
    let first_page_items = first_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(first_page_items.len(), 1);
    let first_profile_id = first_page_items[0]["id"].as_i64().unwrap();
    let cursor = &first_page_body["data"]["next_cursor"];
    assert!(
        cursor.is_object(),
        "profile cursor page should expose next_cursor"
    );
    let cursor_id = cursor["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles?limit=1&after_id={cursor_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let second_page_body: Value = test::read_body_json(resp).await;
    let second_page_items = second_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(second_page_items.len(), 1);
    assert!(
        second_page_items[0]["id"].as_i64().unwrap() > first_profile_id,
        "after_id cursor should advance the profile page"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles?uuid=bad-uuid")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/users/{user_id}/minecraft-profiles?name=bad-name"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/users/{user_id}/minecraft-profiles?name=adminbeta"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["id"], beta);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{beta}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/minecraft-profiles?uuid={beta}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 0);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "admin-profile-delete"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let delete_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileDelete).await;
    assert_eq!(delete_entry.entity_name.as_deref(), Some("AdminBeta"));
    let details: Value = serde_json::from_str(delete_entry.details.as_ref().unwrap())
        .expect("profile delete audit details should be json");
    assert_eq!(details["profile_uuid"], beta);
    assert_eq!(details["profile_name"], "AdminBeta");
    assert_eq!(details["deleted_texture_count"], 0);
    assert_eq!(details["revoked_token_count"], 1);
}

#[actix_web::test]
async fn admin_can_view_single_minecraft_profile_details() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "DetailUser");

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["uuid"], profile_id);
    assert_eq!(body["data"]["name"], "DetailUser");
    assert!(body["data"].get("texture_model").is_none());
    assert!(body["data"].get("uploadable_textures").is_none());

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles/not-a-uuid")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.uuid_invalid");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.not_found");
}

#[actix_web::test]
async fn admin_can_rename_any_minecraft_profile_and_duplicate_names_are_rejected() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "AdminRenameA");
    let second_profile = create_profile!(app, &access, "AdminRenameB");
    let login = ygg_login_selected!(
        app,
        "admin-rename-client",
        first_profile.as_str(),
        "AdminRenameA"
    );

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AdminRenamed" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["uuid"], first_profile);
    assert_eq!(body["data"]["name"], "AdminRenamed");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let rename_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileRename).await;
    assert_eq!(rename_entry.entity_name.as_deref(), Some("AdminRenamed"));

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "admin-rename-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AdminRenameB" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_taken");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{second_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AdminRenameB" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["uuid"], second_profile);
    assert_eq!(body["data"]["name"], "AdminRenameB");
}

#[actix_web::test]
async fn admin_texture_deletes_by_profile_type_and_hash_with_audit_and_blob_cleanup() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "AdminTexOne");
    let second_profile = create_profile!(app, &access, "AdminTexTwo");
    let first_login = ygg_login_selected!(
        app,
        "admin-texture-one",
        first_profile.as_str(),
        "AdminTexOne"
    );
    let second_login = ygg_login_selected!(
        app,
        "admin-texture-two",
        second_profile.as_str(),
        "AdminTexTwo"
    );

    let skin = png_texture_with_color(64, 64, image::Rgba([7, 8, 9, 255]));
    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        None,
        &skin
    );
    assert_eq!(resp.status(), 204);
    let resp = upload_texture_req!(
        app,
        &second_login.access_token,
        &second_profile,
        "skin",
        None,
        &skin
    );
    assert_eq!(resp.status(), 204);
    let shared_hash =
        texture_hash_from_property(&profile_textures!(app, &first_profile), "SKIN").to_string();

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_default_skin_metadata(
        &items[0],
        &first_profile,
        "AdminTexOne",
        expected_default_skin_hash(&first_profile),
    );

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/minecraft-textures/{shared_hash}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let remaining_count = minecraft_texture::Entity::find()
        .filter(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .and_where(texture_blob::Column::Hash.eq(&shared_hash))
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(remaining_count, 0);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/minecraft-profiles/00000000000000000000000000000000/textures/skin")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let delete_count = common::audit_entries(&state, audit::AuditAction::MinecraftTextureDelete)
        .await
        .len();
    assert_eq!(delete_count, 2);
}
