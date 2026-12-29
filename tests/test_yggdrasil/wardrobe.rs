#![expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    common, png_texture_with_color, setup_yggdrasil, texture_multipart_body,
    texture_multipart_body_with_name,
};
use actix_web::test;
use serde_json::Value;

#[actix_web::test]
async fn wardrobe_texture_list_filters_by_type_keyword_pagination_and_user_scope() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "wardrobe-filter",
        "wardrobe-filter-user@example.com",
        "password1234"
    );

    let default_skin = png_texture_with_color(64, 64, image::Rgba([201, 40, 51, 255]));
    let slim_skin = png_texture_with_color(64, 64, image::Rgba([52, 151, 88, 255]));
    let cape = png_texture_with_color(22, 17, image::Rgba([42, 82, 212, 255]));
    let other_user_skin = png_texture_with_color(64, 64, image::Rgba([11, 12, 13, 255]));

    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &default_skin);
    assert_eq!(resp.status(), 200);
    let default_body: Value = test::read_body_json(resp).await;
    let default_id = default_body["data"]["id"].as_i64().unwrap();
    let default_hash = default_body["data"]["hash"].as_str().unwrap().to_string();

    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("slim"), &slim_skin);
    assert_eq!(resp.status(), 200);
    let slim_body: Value = test::read_body_json(resp).await;
    let slim_id = slim_body["data"]["id"].as_i64().unwrap();
    let slim_hash = slim_body["data"]["hash"].as_str().unwrap().to_string();

    let resp = upload_wardrobe_texture_req!(app, &admin_access, "cape", Some("slim"), &cape);
    assert_eq!(resp.status(), 200);
    let cape_body: Value = test::read_body_json(resp).await;
    let cape_id = cape_body["data"]["id"].as_i64().unwrap();
    let cape_hash = cape_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(cape_body["data"]["texture_model"], "default");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{cape_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let cape_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(cape_update_body["data"]["texture_model"], "default");

    let resp =
        upload_wardrobe_texture_req!(app, &user_access, "skin", Some("default"), &other_user_skin);
    assert_eq!(resp.status(), 200);

    let resp =
        list_wardrobe_textures_req!(app, &admin_access, "/api/v1/me/wardrobe/textures?limit=100");
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 3);
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 3);

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?texture_type=skin"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| item["texture_type"] == "skin"));

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?texture_type=cape"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], cape_id);
    assert_eq!(items[0]["hash"], cape_hash);

    let hash_query = format!(
        "/api/v1/me/wardrobe/textures?keyword={}",
        &default_hash[..16]
    );
    let resp = list_wardrobe_textures_req!(app, &admin_access, &hash_query);
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], default_id);

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?keyword=slim"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], slim_id);
    assert_eq!(items[0]["hash"], slim_hash);
    assert_eq!(items[0]["texture_model"], "slim");

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?keyword=skin"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 2);
    assert!(items.iter().all(|item| item["texture_type"] == "skin"));

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?texture_type=skin&keyword=default"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], default_id);
    assert_eq!(items[0]["texture_model"], "default");

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?texture_type=skin&keyword=%20%20"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 2);

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/me/wardrobe/textures?texture_type=skin&limit=1"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["texture_type"], "skin");
    let next_cursor = &body["data"]["next_cursor"];
    let cursor_value = next_cursor["value"]
        .as_str()
        .expect("wardrobe texture page should expose next cursor value");
    let cursor_id = next_cursor["id"]
        .as_i64()
        .expect("wardrobe texture page should expose next cursor id");

    let cursor_uri = format!(
        "/api/v1/me/wardrobe/textures?texture_type=skin&limit=1&after_updated_at={}&after_id={}",
        urlencoding::encode(cursor_value),
        cursor_id
    );
    let resp = list_wardrobe_textures_req!(app, &admin_access, cursor_uri.as_str());
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["texture_type"], "skin");

    let resp = list_wardrobe_textures_req!(
        app,
        &user_access,
        "/api/v1/me/wardrobe/textures?keyword=skin"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_ne!(items[0]["id"], default_id);
    assert_ne!(items[0]["id"], slim_id);
    assert_ne!(items[0]["id"], cape_id);
}

#[actix_web::test]
async fn wardrobe_texture_list_filter_rejects_invalid_query_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let resp = list_wardrobe_textures_req!(
        app,
        &access,
        "/api/v1/me/wardrobe/textures?texture_type=elytra"
    );
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "request.malformed");

    let long_keyword = "a".repeat(97);
    let uri = format!("/api/v1/me/wardrobe/textures?keyword={long_keyword}");
    let resp = list_wardrobe_textures_req!(app, &access, &uri);
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "validation.query_too_long");
}

#[actix_web::test]
async fn wardrobe_texture_names_and_admin_tags_support_user_binding_and_filters() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "wardrobe-tags",
        "wardrobe-tags-user@example.com",
        "password1234"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "name": "User Made",
            "color": "#111111"
        }))
        .to_request();
    assert_service_status!(app, req, 403);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "  Classic  ",
            "color": "#AABBCC",
            "sort_order": 20
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let classic_body: Value = test::read_body_json(resp).await;
    let classic_id = classic_body["data"]["id"].as_i64().unwrap();
    assert_eq!(classic_body["data"]["name"], "Classic");
    assert_eq!(classic_body["data"]["color"], "#aabbcc");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Event",
            "color": "#334455",
            "sort_order": 10
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let event_body: Value = test::read_body_json(resp).await;
    let event_id = event_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/tags")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(tags_body["data"]["total"], 2);
    assert_eq!(tags_body["data"]["limit"], 30);
    assert!(tags_body["data"].get("offset").is_none());
    assert!(tags_body["data"]["next_cursor"].is_null());
    let tags = tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0]["id"], event_id);
    assert_eq!(tags[1]["id"], classic_id);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/tags?limit=30&keyword=cla")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let filtered_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(filtered_tags_body["data"]["total"], 1);
    assert_eq!(filtered_tags_body["data"]["limit"], 30);
    assert!(filtered_tags_body["data"].get("offset").is_none());
    let filtered_tags = filtered_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(filtered_tags.len(), 1);
    assert_eq!(filtered_tags[0]["id"], classic_id);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/tags?limit=1")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first_cursor_page_body: Value = test::read_body_json(resp).await;
    assert_eq!(first_cursor_page_body["data"]["total"], 2);
    assert_eq!(first_cursor_page_body["data"]["limit"], 1);
    assert!(first_cursor_page_body["data"].get("offset").is_none());
    let first_cursor_page_tags = first_cursor_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(first_cursor_page_tags.len(), 1);
    assert_eq!(first_cursor_page_tags[0]["id"], event_id);
    let next_cursor = &first_cursor_page_body["data"]["next_cursor"];
    assert_eq!(next_cursor["sort_order"], 10);
    assert_eq!(next_cursor["name"], "Event");
    assert_eq!(next_cursor["id"], event_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/tags?limit=1&after_sort_order={}&after_name={}&after_id={}",
            next_cursor["sort_order"].as_i64().unwrap(),
            next_cursor["name"].as_str().unwrap(),
            next_cursor["id"].as_i64().unwrap()
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let paged_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(paged_tags_body["data"]["total"], 2);
    assert_eq!(paged_tags_body["data"]["limit"], 1);
    let paged_tags = paged_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(paged_tags.len(), 1);
    assert_eq!(paged_tags[0]["id"], classic_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/tags?limit=30&after_sort_order=20&after_name=Classic&after_id={classic_id}"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let empty_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(empty_tags_body["data"]["total"], 2);
    assert_eq!(empty_tags_body["data"]["limit"], 30);
    assert!(empty_tags_body["data"].get("offset").is_none());
    assert_eq!(
        empty_tags_body["data"]["items"].as_array().unwrap().len(),
        0
    );

    let long_keyword = "a".repeat(97);
    let req = crate::common::request::get()
        .uri(&format!("/api/v1/me/wardrobe/tags?keyword={long_keyword}"))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(invalid_tags_body["code"], "validation.query_too_long");

    let skin = png_texture_with_color(64, 64, image::Rgba([72, 80, 180, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("  Blue Jacket  "), &skin);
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
    assert_eq!(upload_body["data"]["display_name"], "Blue Jacket");
    assert_eq!(upload_body["data"]["name"], "Blue Jacket");
    assert_eq!(upload_body["data"]["library_status"], "private");
    assert_eq!(upload_body["data"]["tags"].as_array().unwrap().len(), 0);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "display_name": "  Renamed Skin  ",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let update_body: Value = test::read_body_json(resp).await;
    assert_eq!(update_body["data"]["display_name"], "Renamed Skin");
    assert_eq!(update_body["data"]["name"], "Renamed Skin");
    assert_eq!(update_body["data"]["texture_model"], "default");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let model_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(model_update_body["data"]["display_name"], "Renamed Skin");
    assert_eq!(model_update_body["data"]["texture_model"], "slim");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "display_name": "  Renamed Again  "
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let name_only_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        name_only_update_body["data"]["display_name"],
        "Renamed Again"
    );
    assert_eq!(name_only_update_body["data"]["texture_model"], "slim");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "default"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let default_model_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        default_model_update_body["data"]["display_name"],
        "Renamed Again"
    );
    assert_eq!(
        default_model_update_body["data"]["texture_model"],
        "default"
    );

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [classic_id, event_id, event_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tagged_body: Value = test::read_body_json(resp).await;
    let bound_tags = tagged_body["data"]["tags"].as_array().unwrap();
    assert_eq!(bound_tags.len(), 2);
    assert_eq!(bound_tags[0]["id"], event_id);
    assert_eq!(bound_tags[1]["id"], classic_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures?keyword=Renamed&tag_ids={event_id},{classic_id}&tag_search_method=all"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["total"], 1);
    assert_eq!(list_body["data"]["items"][0]["id"], texture_id);
    assert_eq!(
        list_body["data"]["items"][0]["display_name"],
        "Renamed Again"
    );
    assert_eq!(list_body["data"]["items"][0]["texture_model"], "default");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures?keyword=Renamed&tag_ids={event_id},999999&tag_search_method=all"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let all_miss_body: Value = test::read_body_json(resp).await;
    assert_eq!(all_miss_body["data"]["total"], 0);
    assert_eq!(
        list_body["data"]["items"][0]["tags"][0]["id"], event_id,
        "wardrobe list should include bound tag metadata"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures?keyword=Renamed&tag_ids={event_id},999999&tag_search_method=any"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let any_body: Value = test::read_body_json(resp).await;
    assert_eq!(any_body["data"]["total"], 1);
    assert_eq!(any_body["data"]["items"][0]["id"], texture_id);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let empty_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(empty_update_body["data"]["display_name"], "Renamed Again");
    assert_eq!(empty_update_body["data"]["texture_model"], "default");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "display_name": null }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let cleared_body: Value = test::read_body_json(resp).await;
    assert_eq!(cleared_body["data"]["display_name"], Value::Null);
    assert_eq!(cleared_body["data"]["name"], texture_hash[..16]);
    assert_eq!(cleared_body["data"]["texture_model"], "default");
}

#[actix_web::test]
async fn wardrobe_texture_tag_boundaries_reject_invalid_duplicate_and_cross_user_inputs() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "tagowner",
        "wardrobe-tag-owner@example.com",
        "password1234"
    );
    let other_access = register_user!(
        app,
        "tagother",
        "wardrobe-tag-other@example.com",
        "password1234"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Featured",
            "color": "#224466"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tag_body: Value = test::read_body_json(resp).await;
    let tag_id = tag_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": " featured ",
            "color": "#112233"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["code"], "texture_library.tag_name_taken");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Broken Color",
            "color": "redred"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let color_body: Value = test::read_body_json(resp).await;
    assert_eq!(color_body["code"], "texture_library.tag_color_invalid");

    let skin = png_texture_with_color(64, 64, image::Rgba([11, 90, 140, 255]));
    let resp = upload_wardrobe_texture_req!(app, &user_access, "skin", Some("default"), &skin);
    assert_eq!(resp.status(), 200);
    let texture_body: Value = test::read_body_json(resp).await;
    let texture_id = texture_body["data"]["id"].as_i64().unwrap();

    let other_skin = png_texture_with_color(64, 64, image::Rgba([22, 91, 141, 255]));
    let resp =
        upload_wardrobe_texture_req!(app, &other_access, "skin", Some("default"), &other_skin);
    assert_eq!(resp.status(), 200);
    let other_texture_body: Value = test::read_body_json(resp).await;
    let other_texture_id = other_texture_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{other_texture_id}/tags"
        ))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let cross_user_body: Value = test::read_body_json(resp).await;
    assert_eq!(cross_user_body["code"], "wardrobe.texture_not_found");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{other_texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let cross_user_patch_body: Value = test::read_body_json(resp).await;
    assert_eq!(cross_user_patch_body["code"], "wardrobe.texture_not_found");

    for missing_texture_id in [0, 9_999_999] {
        let req = crate::common::request::patch()
            .uri(&format!(
                "/api/v1/me/wardrobe/textures/{missing_texture_id}"
            ))
            .insert_header(common::bearer_header(&user_access))
            .set_json(serde_json::json!({
                "texture_model": "slim"
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 404);
        let missing_texture_body: Value = test::read_body_json(resp).await;
        assert_eq!(missing_texture_body["code"], "wardrobe.texture_not_found");
    }

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "wide"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let valid_model_body: Value = test::read_body_json(resp).await;
    assert_eq!(valid_model_body["data"]["texture_model"], "slim");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id, 999999] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_tag_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_tag_body["code"], "texture_library.tag_not_found");

    let too_many_tag_ids = (1..=17).collect::<Vec<_>>();
    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": too_many_tag_ids }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let too_many_body: Value = test::read_body_json(resp).await;
    assert_eq!(too_many_body["code"], "texture_library.too_many_tags");

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures?tag_ids=-1")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "display_name": "x".repeat(97) }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let long_name_body: Value = test::read_body_json(resp).await;
    assert_eq!(long_name_body["code"], "wardrobe.texture_name_invalid");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/texture-library/tags/{tag_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        list_body["data"]["items"][0]["tags"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[actix_web::test]
async fn wardrobe_texture_admin_tag_crud_handles_update_pagination_and_missing_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "tagcruduser",
        "wardrobe-tag-crud-user@example.com",
        "password1234"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Alpha",
            "color": "#112233",
            "sort_order": 20
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let alpha_body: Value = test::read_body_json(resp).await;
    let alpha_id = alpha_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Beta",
            "color": "#445566",
            "sort_order": 10
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let beta_body: Value = test::read_body_json(resp).await;
    let beta_id = beta_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{alpha_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "name": "User Rename" }))
        .to_request();
    assert_service_status!(app, req, 403);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "  Gamma  ",
            "color": "#DDEEFF",
            "sort_order": 5
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated_body: Value = test::read_body_json(resp).await;
    assert_eq!(updated_body["data"]["name"], "Gamma");
    assert_eq!(updated_body["data"]["color"], "#ddeeff");
    assert_eq!(updated_body["data"]["sort_order"], 5);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/texture-library/tags?limit=1")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first_page_body: Value = test::read_body_json(resp).await;
    assert_eq!(first_page_body["data"]["total"], 2);
    assert_eq!(first_page_body["data"]["limit"], 1);
    assert!(first_page_body["data"].get("offset").is_none());
    assert_eq!(first_page_body["data"]["items"][0]["id"], alpha_id);
    assert_eq!(first_page_body["data"]["items"][0]["name"], "Gamma");
    let next_cursor = &first_page_body["data"]["next_cursor"];
    assert_eq!(next_cursor["sort_order"], 5);
    assert_eq!(next_cursor["name"], "Gamma");
    assert_eq!(next_cursor["id"], alpha_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/tags?limit=1&after_sort_order={}&after_name={}&after_id={}",
            next_cursor["sort_order"].as_i64().unwrap(),
            next_cursor["name"].as_str().unwrap(),
            next_cursor["id"].as_i64().unwrap()
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let second_page_body: Value = test::read_body_json(resp).await;
    assert_eq!(second_page_body["data"]["items"][0]["id"], beta_id);
    assert_eq!(second_page_body["data"]["items"][0]["name"], "Beta");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{beta_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": " gamma " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["code"], "texture_library.tag_name_taken");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{beta_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let blank_body: Value = test::read_body_json(resp).await;
    assert_eq!(blank_body["code"], "texture_library.tag_name_invalid");

    let req = crate::common::request::patch()
        .uri("/api/v1/admin/texture-library/tags/999999")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "Missing" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_body["code"], "texture_library.tag_not_found");

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/texture-library/tags/999999")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_delete_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_delete_body["code"], "texture_library.tag_not_found");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/texture-library/tags/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/tags")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let user_tags_body: Value = test::read_body_json(resp).await;
    let user_tags = user_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(user_tags.len(), 1);
    assert_eq!(user_tags[0]["id"], beta_id);
    assert_eq!(user_tags[0]["name"], "Beta");
}
