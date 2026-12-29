#![expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, common, decode_textures_property, png_texture_with_color,
    publish_test_library_texture, setup_yggdrasil, texture_hash_from_property,
    texture_multipart_body, texture_multipart_body_with_name,
};
use actix_web::test;
use aster_yggdrasil::config::texture_library::{
    TEXTURE_LIBRARY_ENABLED, TEXTURE_LIBRARY_REVIEW_REQUIRED,
};
use serde_json::Value;

#[actix_web::test]
async fn public_texture_library_lists_public_textures_and_copies_to_user_wardrobe() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "publisher",
        "texture-publisher@example.com",
        "password1234"
    );
    let consumer_access = register_user!(
        app,
        "consumer",
        "texture-consumer@example.com",
        "password1234"
    );
    let blank_consumer_access = register_user!(
        app,
        "blankconsumer",
        "texture-blank-consumer@example.com",
        "password1234"
    );
    let null_consumer_access = register_user!(
        app,
        "nullconsumer",
        "texture-null-consumer@example.com",
        "password1234"
    );
    let invalid_consumer_access = register_user!(
        app,
        "invalidconsumer",
        "texture-invalid-consumer@example.com",
        "password1234"
    );
    let legacy_consumer_access = register_user!(
        app,
        "legacyconsumer",
        "texture-legacy-consumer@example.com",
        "password1234"
    );
    let fallback_publisher_access = register_user!(
        app,
        "plainpublisher",
        "plain-publisher@example.com",
        "password1234"
    );

    let req = crate::common::request::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "display_name": "  Texture Artist  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let publisher =
        common::accounts::account_by_identifier(&state, "texture-publisher@example.com")
            .await
            .expect("publisher user should exist");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Featured",
            "color": "#228855",
            "sort_order": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tag_body: Value = test::read_body_json(resp).await;
    let tag_id = tag_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri("/api/v1/pub/texture-library/tags?limit=1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(public_tags_body["data"]["total"], 1);
    assert_eq!(public_tags_body["data"]["limit"], 1);
    assert!(public_tags_body["data"].get("offset").is_none());
    assert!(public_tags_body["data"]["next_cursor"].is_null());
    let public_tags = public_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(public_tags.len(), 1);
    assert_eq!(public_tags[0]["id"], tag_id);
    assert_eq!(public_tags[0]["name"], "Featured");
    assert!(
        !public_tags_body
            .to_string()
            .contains("texture-publisher@example.com"),
        "public tag list must not expose uploader data"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/pub/texture-library/tags?limit=30&keyword=fea")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let filtered_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(filtered_public_tags_body["data"]["total"], 1);
    assert_eq!(filtered_public_tags_body["data"]["limit"], 30);
    assert!(filtered_public_tags_body["data"].get("offset").is_none());
    let filtered_public_tags = filtered_public_tags_body["data"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(filtered_public_tags.len(), 1);
    assert_eq!(filtered_public_tags[0]["id"], tag_id);

    let req = crate::common::request::get()
        .uri("/api/v1/pub/texture-library/tags?limit=30&keyword=missing")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let missing_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_public_tags_body["data"]["total"], 0);
    assert_eq!(
        missing_public_tags_body["data"]["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/tags?limit=30&after_sort_order=1&after_name=Featured&after_id={tag_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let empty_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(empty_public_tags_body["data"]["total"], 1);
    assert_eq!(empty_public_tags_body["data"]["limit"], 30);
    assert!(empty_public_tags_body["data"].get("offset").is_none());
    assert_eq!(
        empty_public_tags_body["data"]["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let long_keyword = "a".repeat(97);
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/tags?keyword={long_keyword}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        invalid_public_tags_body["code"],
        "validation.query_too_long"
    );

    let public_skin = png_texture_with_color(64, 64, image::Rgba([170, 44, 55, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("slim"), Some("  Public Jacket  "), &public_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&publisher_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_upload_body: Value = test::read_body_json(resp).await;
    let public_texture_id = public_upload_body["data"]["id"].as_i64().unwrap();
    let public_hash = public_upload_body["data"]["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let submission_body: Value = test::read_body_json(resp).await;
    assert_eq!(submission_body["data"]["library_status"], "pending_review");
    let public_round_id = submission_body["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{public_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "review_note": "good texture",
            "tag_ids": [tag_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let approved_body: Value = test::read_body_json(resp).await;
    assert_eq!(approved_body["data"]["library_status"], "published");
    assert_eq!(
        approved_body["data"]["uploader"]["avatar"]["url_512"],
        Value::Null
    );

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/tags"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let private_skin = png_texture_with_color(64, 64, image::Rgba([171, 45, 56, 255]));
    let resp = upload_wardrobe_texture_req!(
        app,
        &publisher_access,
        "skin",
        Some("default"),
        &private_skin
    );
    assert_eq!(resp.status(), 200);
    let private_body: Value = test::read_body_json(resp).await;
    let private_texture_id = private_body["data"]["id"].as_i64().unwrap();
    let private_hash = private_body["data"]["hash"].as_str().unwrap().to_string();

    let fallback_skin = png_texture_with_color(64, 64, image::Rgba([172, 46, 57, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Fallback Skin"), &fallback_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&fallback_publisher_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let fallback_body: Value = test::read_body_json(resp).await;
    let fallback_texture_id = fallback_body["data"]["id"].as_i64().unwrap();
    let fallback_hash = fallback_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{fallback_texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&fallback_publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let fallback_submission: Value = test::read_body_json(resp).await;
    let fallback_round_id = fallback_submission["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{fallback_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "fallback ok" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?texture_type=skin&keyword=Public&tag_ids={tag_id}&tag_search_method=all"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let library_body: Value = test::read_body_json(resp).await;
    assert_eq!(library_body["data"]["total"], 1);
    let public_items = library_body["data"]["items"].as_array().unwrap();
    assert_eq!(public_items[0]["id"], public_texture_id);
    assert_eq!(public_items[0]["name"], "Public Jacket");
    assert_eq!(public_items[0]["tags"][0]["id"], tag_id);
    assert_eq!(
        public_items[0]["uploader"]["public_uuid"],
        publisher.account().public_id().get().simple().to_string()
    );
    assert_eq!(public_items[0]["uploader"]["id"], publisher.id());
    assert_eq!(public_items[0]["uploader"]["username"], "publisher");
    assert_eq!(public_items[0]["uploader"]["name"], "Texture Artist");
    assert_eq!(public_items[0]["uploader"]["avatar"]["source"], "none");
    assert_eq!(
        public_items[0]["uploader"]["avatar"]["url_512"],
        Value::Null
    );
    assert_eq!(public_items[0]["uploader"]["email"], Value::Null);
    assert!(
        !library_body
            .to_string()
            .contains("texture-publisher@example.com"),
        "public library response must not expose uploader email"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?texture_type=skin&keyword=Public&tag_ids={tag_id},999999&tag_search_method=any"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let any_library_body: Value = test::read_body_json(resp).await;
    assert_eq!(any_library_body["data"]["total"], 1);
    assert_eq!(
        any_library_body["data"]["items"][0]["id"],
        public_texture_id
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?texture_type=skin&keyword=Public&tag_ids={tag_id},999999&tag_search_method=all"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let all_public_miss_body: Value = test::read_body_json(resp).await;
    assert_eq!(all_public_miss_body["data"]["total"], 0);

    let req = crate::common::request::get()
        .uri("/api/v1/pub/texture-library/textures?tag_ids=-1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_tag_ids_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        invalid_tag_ids_body["code"],
        "texture_library.tag_filter_invalid"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{public_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let detail_body: Value = test::read_body_json(resp).await;
    assert_eq!(detail_body["data"]["id"], public_texture_id);
    assert_eq!(detail_body["data"]["name"], "Public Jacket");
    assert_eq!(detail_body["data"]["tags"][0]["id"], tag_id);
    assert_eq!(
        detail_body["data"]["uploader"]["public_uuid"],
        publisher.account().public_id().get().simple().to_string()
    );
    assert_eq!(detail_body["data"]["uploader"]["id"], publisher.id());
    assert_eq!(detail_body["data"]["uploader"]["username"], "publisher");
    assert_eq!(detail_body["data"]["uploader"]["name"], "Texture Artist");
    assert_eq!(detail_body["data"]["uploader"]["avatar"]["source"], "none");
    assert_eq!(
        detail_body["data"]["uploader"]["avatar"]["url_512"],
        Value::Null
    );
    assert!(
        !detail_body
            .to_string()
            .contains("texture-publisher@example.com"),
        "public texture detail must not expose uploader email"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/pub/texture-library/textures?keyword=Fallback")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let fallback_library_body: Value = test::read_body_json(resp).await;
    assert_eq!(fallback_library_body["data"]["total"], 1);
    assert_eq!(
        fallback_library_body["data"]["items"][0]["uploader"]["name"],
        "plainpublisher"
    );
    assert!(
        !fallback_library_body
            .to_string()
            .contains("plain-publisher@example.com"),
        "public library response must not expose fallback uploader email"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures?keyword={}",
            &private_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let library_body: Value = test::read_body_json(resp).await;
    assert_eq!(library_body["data"]["total"], 0);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{private_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let private_detail_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        private_detail_body["code"],
        "texture_library.texture_not_found"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/pub/texture-library/textures/0")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let invalid_detail_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        invalid_detail_body["code"],
        "texture_library.texture_not_found"
    );

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .to_request();
    assert_service_status!(app, req, 401);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{private_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .insert_header(("Content-Type", "application/json"))
        .set_payload("{}")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_body["code"], "texture_library.texture_not_found");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&invalid_consumer_access))
        .insert_header(("Content-Type", "application/json"))
        .set_payload("{")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let malformed_body: Value = test::read_body_json(resp).await;
    assert_eq!(malformed_body["code"], "request.malformed");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&legacy_consumer_access))
        .insert_header(("Content-Type", "application/json"))
        .set_payload("{}")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let legacy_copy_body: Value = test::read_body_json(resp).await;
    assert_eq!(legacy_copy_body["data"]["display_name"], "Public Jacket");
    assert_eq!(legacy_copy_body["data"]["name"], "Public Jacket");

    let conflict_skin = png_texture_with_color(64, 64, image::Rgba([173, 47, 58, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Taken Name"), &conflict_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&consumer_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "  Taken Name  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let taken_body: Value = test::read_body_json(resp).await;
    assert_eq!(taken_body["code"], "wardrobe.texture_name_taken");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "  Library Copy  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let copied_body: Value = test::read_body_json(resp).await;
    let copied_id = copied_body["data"]["id"].as_i64().unwrap();
    assert_ne!(copied_id, public_texture_id);
    assert_eq!(copied_body["data"]["hash"], public_hash);
    assert_eq!(copied_body["data"]["display_name"], "Library Copy");
    assert_eq!(copied_body["data"]["name"], "Library Copy");
    assert_eq!(copied_body["data"]["tags"][0]["id"], tag_id);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "Should Not Rename" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["data"]["id"], copied_id);
    assert_eq!(duplicate_body["data"]["name"], "Library Copy");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&blank_consumer_access))
        .set_json(serde_json::json!({ "display_name": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let blank_copy_body: Value = test::read_body_json(resp).await;
    assert_eq!(blank_copy_body["data"]["display_name"], Value::Null);
    assert_ne!(blank_copy_body["data"]["name"], "Public Jacket");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{fallback_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&null_consumer_access))
        .set_json(serde_json::json!({ "display_name": null }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let null_copy_body: Value = test::read_body_json(resp).await;
    assert_eq!(null_copy_body["data"]["hash"], fallback_hash);
    assert_eq!(null_copy_body["data"]["display_name"], Value::Null);
    assert_ne!(null_copy_body["data"]["name"], "Fallback Skin");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&invalid_consumer_access))
        .set_json(serde_json::json!({ "display_name": "x".repeat(97) }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_name_body: Value = test::read_body_json(resp).await;
    assert_eq!(invalid_name_body["code"], "wardrobe.texture_name_invalid");

    let resp = list_wardrobe_textures_req!(
        app,
        &consumer_access,
        "/api/v1/me/wardrobe/textures?limit=100"
    );
    assert_eq!(resp.status(), 200);
    let wardrobe_body: Value = test::read_body_json(resp).await;
    let copied_items = wardrobe_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["hash"] == public_hash)
        .collect::<Vec<_>>();
    assert_eq!(copied_items.len(), 1);
    assert_eq!(copied_items[0]["id"], copied_id);
}

#[actix_web::test]
async fn texture_library_submission_respects_review_and_enabled_config() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let skin = png_texture_with_color(64, 64, image::Rgba([90, 120, 150, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Review Skin"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let pending_body: Value = test::read_body_json(resp).await;
    assert_eq!(pending_body["data"]["library_status"], "pending_review");
    let texture_round_id = pending_body["data"]["library_round_id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{texture_round_id}/reject"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "review_note": "needs cleanup" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rejected_body: Value = test::read_body_json(resp).await;
    assert_eq!(rejected_body["data"]["library_status"], "rejected");
    assert_eq!(
        rejected_body["data"]["library_review_note"],
        "needs cleanup"
    );

    common::store_setting(&state, TEXTURE_LIBRARY_REVIEW_REQUIRED.key(), "false").await;

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let published_body: Value = test::read_body_json(resp).await;
    assert_eq!(published_body["data"]["library_status"], "published");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    common::store_setting(&state, TEXTURE_LIBRARY_ENABLED.key(), "false").await;

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/pub/texture-library/textures/{texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let disabled_body: Value = test::read_body_json(resp).await;
    assert_eq!(disabled_body["code"], "texture_library.disabled");
}

#[actix_web::test]
async fn user_library_withdrawal_keeps_the_texture_wearable() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access =
        register_user!(app, "wearpub", "wear-publisher@example.com", "password1234");

    // The same file dedupes onto the published wardrobe texture, so the
    // library texture ends up bound to the publisher's profile.
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Wear Target",
        image::Rgba([93, 0, 12, 255]),
    )
    .await;
    let wear_png = png_texture_with_color(64, 64, image::Rgba([93, 0, 12, 255]));
    let profile_id = create_profile!(app, &publisher_access, "Wearer");
    let publisher_login = ygg_login!(app, "wear-publisher@example.com", "wear-client");
    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &wear_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let worn_hash = texture_hash_from_property(&textures, "SKIN").to_string();

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Self-withdrawal only leaves the library; the binding — and with it the
    // protocol consumption grant — stays intact.
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "wearing must survive self-withdrawal");
}
