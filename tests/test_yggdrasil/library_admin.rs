#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    common, create_operator_user, decode_textures_property, expected_default_skin_hash,
    png_texture_with_color, publish_test_library_texture, setup_yggdrasil,
    texture_hash_from_property, texture_multipart_body_with_name,
};
use actix_web::test;
use aster_yggdrasil::config::texture_library::TEXTURE_LIBRARY_REVIEW_REQUIRED;
use aster_yggdrasil::db::repository::texture_blob_repo;
use aster_yggdrasil::entities::{minecraft_profile_texture, minecraft_texture, wardrobe_item};
use aster_yggdrasil::services::{ops::audit, user};
use aster_yggdrasil::types::user::AvatarSource;
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde_json::Value;

#[actix_web::test]
async fn texture_library_admin_filters_permissions_and_state_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let texture_operator_access = create_operator_user(
        &app,
        &admin_access,
        "texture-reviewer",
        "texture-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let users_operator_access = create_operator_user(
        &app,
        &admin_access,
        "users-reviewer",
        "users-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;
    let user_access = register_user!(
        app,
        "libraryedgeuser",
        "library-edge-user@example.com",
        "password1234"
    );
    let other_access = register_user!(
        app,
        "libraryother",
        "library-other@example.com",
        "password1234"
    );
    let owner = common::accounts::account_by_identifier(&state, "library-edge-user@example.com")
        .await
        .expect("library owner should exist");
    user::profile::set_avatar_source(&state, &owner, AvatarSource::Gravatar)
        .await
        .expect("owner avatar source should update");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Edge",
            "color": "#2277aa",
            "sort_order": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tag_body: Value = test::read_body_json(resp).await;
    let tag_id = tag_body["data"]["id"].as_i64().unwrap();

    let skin = png_texture_with_color(64, 64, image::Rgba([22, 44, 66, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Edge Review"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&user_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&other_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let scope_submission: Value = test::read_body_json(resp).await;
    let scope_round_id = scope_submission["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&users_operator_access))
        .set_json(serde_json::json!({ "review_note": "blocked" }))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "auth.admin_required");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/reject"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let blank_reject_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        blank_reject_body["code"],
        "texture_library.review_note_invalid"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/texture-library/textures?library_status=pending_review&published=false")
        .insert_header(common::bearer_header(&texture_operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let pending_list: Value = test::read_body_json(resp).await;
    assert_eq!(pending_list["data"]["total"], 1);
    assert_eq!(pending_list["data"]["items"][0]["id"], texture_id);
    assert_eq!(
        pending_list["data"]["items"][0]["uploader"]["avatar"]["url_512"],
        "https://www.gravatar.com/avatar/3fcb49d34400dab425783471044923f4?d=identicon&s=512&r=g"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures?texture_type=skin&tag_ids={tag_id}&tag_search_method=all&keyword=Edge"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let filtered_list: Value = test::read_body_json(resp).await;
    assert_eq!(filtered_list["data"]["total"], 1);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({
            "review_note": "approved",
            "tag_ids": [tag_id, tag_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let approved_body: Value = test::read_body_json(resp).await;
    assert_eq!(approved_body["data"]["library_status"], "published");
    assert_eq!(approved_body["data"]["library_review_note"], "approved");
    assert_eq!(
        approved_body["data"]["uploader"]["avatar"]["url_512"],
        "https://www.gravatar.com/avatar/3fcb49d34400dab425783471044923f4?d=identicon&s=512&r=g"
    );

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "again" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let approve_again_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        approve_again_body["code"],
        "texture_library.texture_not_pending"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/texture-library/textures?published=true&library_status=published")
        .insert_header(common::bearer_header(&texture_operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let published_list: Value = test::read_body_json(resp).await;
    assert_eq!(published_list["data"]["total"], 1);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let withdrawn_body: Value = test::read_body_json(resp).await;
    assert_eq!(withdrawn_body["data"]["library_status"], "private");
    assert_eq!(withdrawn_body["data"]["library_review_note"], Value::Null);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/unpublish"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "not published" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let unpublish_private_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        unpublish_private_body["code"],
        "texture_library.texture_not_published"
    );

    common::store_setting(&state, TEXTURE_LIBRARY_REVIEW_REQUIRED.key(), "false").await;

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Withdrawing the submission is the explicit way a texture leaves the
    // public library.
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let private_body: Value = test::read_body_json(resp).await;
    assert_eq!(private_body["data"]["library_status"], "private");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let hidden_list: Value = test::read_body_json(resp).await;
    assert_eq!(hidden_list["data"]["total"], 0);
}

#[actix_web::test]
async fn admin_texture_library_delete_removes_texture_profile_bindings_and_audit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let owner_access = register_user!(app, "libdel", "libdel@example.com", "password1234");
    let profile_uuid = create_profile!(app, &owner_access, "DeleteLibraryTex");

    let skin = png_texture_with_color(64, 64, image::Rgba([99, 33, 77, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Delete Me"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{profile_uuid}/textures/skin"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let binding_count = minecraft_profile_texture::Entity::find()
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(binding_count, 1);
    assert_eq!(
        texture_hash_from_property(&profile_textures!(app, &profile_uuid), "SKIN"),
        texture_hash
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let duplicate_delete_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        duplicate_delete_body["code"],
        "texture_library.texture_not_found"
    );

    let binding_count = minecraft_profile_texture::Entity::find()
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(
        binding_count, 0,
        "profile binding must be explicitly removed"
    );
    let texture_count = minecraft_texture::Entity::find_by_id(texture_id)
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(texture_count, 0);
    assert_eq!(
        texture_hash_from_property(&profile_textures!(app, &profile_uuid), "SKIN"),
        expected_default_skin_hash(&profile_uuid),
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_body["code"], "texture_library.texture_not_found");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_list: Value = test::read_body_json(resp).await;
    assert_eq!(admin_list["data"]["total"], 0);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit = common::audit_entries(&state, audit::AuditAction::MinecraftTextureDelete)
        .await
        .into_iter()
        .find(|entry| entry.entity_id == Some(texture_id))
        .expect("admin texture library delete should write audit");
    let details: Value = serde_json::from_str(&audit.details.unwrap()).unwrap();
    assert_eq!(details["texture_hash"], texture_hash);
    assert_eq!(details["library_status"], "private");
    assert_eq!(details["profile_binding_count"], 1);
}

#[actix_web::test]
async fn admin_texture_library_delete_published_texture_hides_public_library_entry() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let owner_access = register_user!(app, "libpubdel", "libpubdel@example.com", "password1234");
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &owner_access,
        "Delete Published",
        image::Rgba([20, 110, 190, 255]),
    )
    .await;
    let texture = minecraft_texture::Entity::find_by_id(texture_id)
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("published texture should exist");
    let texture_hash = texture_blob_repo::find_by_id(state.writer_db(), texture.blob_id)
        .await
        .unwrap()
        .unwrap()
        .hash;

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_list: Value = test::read_body_json(resp).await;
    assert_eq!(public_list["data"]["total"], 1);

    let all_items = wardrobe_item::Entity::find()
        .all(state.writer_db())
        .await
        .unwrap();
    eprintln!(
        "PRE_DELETE_DEBUG: texture_id={texture_id} items={:?}",
        all_items
            .iter()
            .map(|item| item.texture_id)
            .collect::<Vec<_>>()
    );
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let hidden_public_list: Value = test::read_body_json(resp).await;
    assert_eq!(hidden_public_list["data"]["total"], 0);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit = common::audit_entries(&state, audit::AuditAction::MinecraftTextureDelete)
        .await
        .into_iter()
        .find(|entry| entry.entity_id == Some(texture_id))
        .expect("published texture delete should write audit");
    let details: Value = serde_json::from_str(&audit.details.unwrap()).unwrap();
    assert_eq!(details["library_status"], "published");
    assert_eq!(details["profile_binding_count"], 0);
}

#[actix_web::test]
async fn admin_texture_library_delete_enforces_scope_and_not_found_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let texture_operator_access = create_operator_user(
        &app,
        &admin_access,
        "tdelop",
        "tdelop@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let users_operator_access = create_operator_user(
        &app,
        &admin_access,
        "tdeluser",
        "tdeluser@example.com",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/texture-library/textures/1")
        .to_request();
    let (status, _) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 401);

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/texture-library/textures/1")
        .insert_header(common::bearer_header(&users_operator_access))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "auth.admin_required");

    for texture_id in [0, 9_999_999] {
        let req = crate::common::request::delete()
            .uri(&format!(
                "/api/v1/admin/texture-library/textures/{texture_id}"
            ))
            .insert_header(common::bearer_header(&texture_operator_access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 404);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "texture_library.texture_not_found");
    }
}
