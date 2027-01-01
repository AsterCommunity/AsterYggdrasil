#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::common::accounts::launcher_session_extras;
use crate::{
    YggLogin, assert_ygg_error, audit_entry, common, decode_textures_property, png_texture,
    setup_yggdrasil, setup_yggdrasil_with_memory_cache, texture_hash_from_property,
    texture_multipart_body,
};
use actix_web::{http::header, test};
use aster_yggdrasil::config::yggdrasil::YGGDRASIL_PROFILE_NAME_POLICY;
use aster_yggdrasil::services::ops::audit;
use serde_json::Value;

#[actix_web::test]
async fn minecraft_profile_management_validates_names_and_lists_profiles() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    for invalid_name in ["ab", "bad-name", "nonascii猫", "ABCDEFGHIJKLMNOPQ"] {
        let req = crate::common::request::post()
            .uri("/api/v1/me/minecraft-profiles")
            .insert_header(common::bearer_header(&access))
            .set_json(serde_json::json!({ "name": invalid_name }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "minecraft_profile.name_invalid");
    }

    // The search below matches UUIDs too: the name has letters no hex UUID contains.
    let min_profile = create_profile!(app, &access, "Xy1");
    let max_profile = create_profile!(app, &access, "ABCDEFGHIJKLMNOP");

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], min_profile);
    assert_eq!(items[0]["name"], "Xy1");
    assert_eq!(items[1]["id"], max_profile);
    assert_eq!(items[1]["name"], "ABCDEFGHIJKLMNOP");

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles?limit=9999")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles?limit=1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(page_items.len(), 1);
    assert_eq!(page_items[0]["id"], min_profile);
    let profile_cursor_id = body["data"]["next_cursor"]["id"]
        .as_i64()
        .expect("minecraft profile page should expose next cursor id");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles?limit=1&after_id={profile_cursor_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(page_items.len(), 1);
    assert_eq!(page_items[0]["id"], max_profile);

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles?query=Xy1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let search_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(search_items.len(), 1);
    assert_eq!(search_items[0]["id"], min_profile);
    assert_eq!(search_items[0]["name"], "Xy1");

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles?query=mnop")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let search_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(search_items[0]["id"], max_profile);

    let uuid_fragment = &min_profile[..12];
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles?query={uuid_fragment}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let search_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(search_items[0]["id"], min_profile);

    let long_query = "a".repeat(65);
    let req = crate::common::request::get()
        .uri(&format!("/api/v1/me/minecraft-profiles?query={long_query}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let user_id = body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/users/{user_id}/minecraft-profiles"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let admin_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_items.len(), 2);
    assert_eq!(admin_items[0]["id"], min_profile);
    assert_eq!(admin_items[1]["id"], max_profile);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/users/{user_id}/minecraft-profiles?limit=1"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let admin_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_page_items.len(), 1);
    assert_eq!(admin_page_items[0]["id"], min_profile);
    let admin_profile_cursor_id = body["data"]["next_cursor"]["id"]
        .as_i64()
        .expect("admin user minecraft profile page should expose next cursor id");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/users/{user_id}/minecraft-profiles?limit=1&after_id={admin_profile_cursor_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let admin_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_page_items.len(), 1);
    assert_eq!(admin_page_items[0]["id"], max_profile);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/me/minecraft-profiles/{min_profile}"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "NewName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert!(!resp.status().is_success());

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items[0]["name"], "Xy1");
}

#[actix_web::test]
async fn profile_name_policy_canonicalizes_writes_and_rejects_unsafe_lookups() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    common::store_setting(
        &state,
        YGGDRASIL_PROFILE_NAME_POLICY.key(),
        r"[\p{L}0-9_-]{2,16}",
    )
    .await;

    let profile_id = create_profile!(app, &access, "测\u{feff}试玩家");
    let name = "测试玩家";
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/api/users/profiles/minecraft/{}",
            urlencoding::encode(name)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let found: Value = test::read_body_json(resp).await;
    assert_eq!(found["id"], profile_id);
    assert_eq!(found["name"], name);

    for (input, code) in [
        ("测试\u{200b}玩家", "minecraft_profile.name_taken"),
        ("\t\u{85}\u{202e}", "minecraft_profile.name_invalid"),
        ("wrong!", "minecraft_profile.name_invalid"),
    ] {
        let req = crate::common::request::post()
            .uri("/api/v1/me/minecraft-profiles")
            .insert_header(common::bearer_header(&access))
            .set_json(serde_json::json!({ "name": input }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], code);
    }
    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/minecraft-profiles/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "Cafe\u{301}\r\n-01" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let renamed: Value = test::read_body_json(resp).await;
    assert_eq!(renamed["data"]["name"], "Café-01");
    assert_eq!(renamed["data"]["id"], profile_id);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!([name, "CAFE\u{301}-01"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profiles: Value = test::read_body_json(resp).await;
    assert_eq!(
        profiles,
        serde_json::json!([{"id": profile_id, "name": "Café-01"}])
    );

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["Café\0-01"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn minecraft_profile_duplicate_names_are_rejected_until_deleted() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let first_profile = create_profile!(app, &access, "ReusedName");

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "ReusedName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_taken");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/minecraft-profiles/{first_profile}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "ReusedName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["name"], "ReusedName");
}

#[actix_web::test]
async fn minecraft_profile_rename_updates_name_and_temporarily_invalidates_bound_tokens() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "RenameOld");
    let login = ygg_login!(app, "admin@example.com", "rename-client");
    validate_ygg_token_status!(app, &login.access_token, "rename-client", 204);

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/minecraft-profiles/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameNew" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], profile_id);
    assert_eq!(body["data"]["name"], "RenameNew");

    let extras = launcher_session_extras(&state, &login.access_token).await;
    assert!(
        extras.temporarily_invalidated_at.is_some(),
        "bound token should become temporarily invalid after profile rename"
    );

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "rename-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "rename-server"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "rename-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["selectedProfile"]["id"], profile_id);
    assert_eq!(body["selectedProfile"]["name"], "RenameNew");
    let refreshed_access = body["accessToken"].as_str().unwrap().to_string();
    validate_ygg_token_status!(app, &refreshed_access, "rename-client", 204);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let rename_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileRename).await;
    assert_eq!(
        rename_entry.entity_type,
        audit::AuditEntityType::MinecraftProfile
    );
    assert_eq!(rename_entry.entity_name.as_deref(), Some("RenameNew"));
    let details: Value = serde_json::from_str(rename_entry.details.as_ref().unwrap())
        .expect("profile rename audit details should be json");
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["old_profile_name"], "RenameOld");
    assert_eq!(details["new_profile_name"], "RenameNew");
    assert_eq!(details["temporarily_invalidated_token_count"], 1);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=20")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let item = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_profile_rename")
        .expect("profile rename audit entry should be listed");
    assert_eq!(
        item["presentation"]["detail"]["code"],
        "minecraft_profile_renamed"
    );
}

#[actix_web::test]
async fn yggdrasil_profile_name_summary_cache_refreshes_after_rename() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "NameCacheOld");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["NameCacheOld"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], profile_id);
    assert_eq!(body[0]["name"], "NameCacheOld");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/minecraft-profiles/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "NameCacheNew" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["NameCacheOld"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 0);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["NameCacheNew"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], profile_id);
    assert_eq!(body[0]["name"], "NameCacheNew");
}

#[actix_web::test]
async fn yggdrasil_profile_by_name_serves_existing_missing_and_case_folded_names() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "FoldCase1");

    // Existing name: the 26.x NameAndId shape — exactly `id` and `name`.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/api/users/profiles/minecraft/FoldCase1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body.as_object().unwrap().len(),
        2,
        "26.x NameAndId carries only id and name"
    );
    assert_eq!(body["id"], profile_id);
    assert_eq!(body["name"], "FoldCase1");

    // Letter case does not matter, as in the batch lookup.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/api/users/profiles/minecraft/foldCASE1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], profile_id);
    assert_eq!(body["name"], "FoldCase1");

    // A well-formed unknown name is a bare 404; the 26.x client reads null.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/api/users/profiles/minecraft/MissingName")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    // A name no live profile can carry is rejected like in the batch lookup.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/api/users/profiles/minecraft/bad-name")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn minecraft_profile_rename_rejects_invalid_duplicate_missing_and_foreign_profiles() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "RenameOne");
    let second_profile = create_profile!(app, &access, "RenameTwo");
    let user_access = register_user!(
        app,
        "rename-user",
        "rename-user@example.com",
        "password1234"
    );

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{first_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "bad-name" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_invalid");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{first_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameTwo" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_taken");

    let req = crate::common::request::put()
        .uri("/api/v1/me/minecraft-profiles/not-a-uuid/name")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameOk" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.uuid_invalid");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{second_profile}/name"
        ))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "name": "StolenName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.not_found");

    let missing_uuid = "00000000000000000000000000000000";
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/me/minecraft-profiles/{missing_uuid}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameOk" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.not_found");
}

#[actix_web::test]
async fn minecraft_profile_rename_same_name_is_noop_for_tokens() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "SameRename");
    let login = ygg_login!(app, "admin@example.com", "same-rename-client");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/me/minecraft-profiles/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "SameRename" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], profile_id);
    assert_eq!(body["data"]["name"], "SameRename");

    let extras = launcher_session_extras(&state, &login.access_token).await;
    assert!(extras.temporarily_invalidated_at.is_none());
    validate_ygg_token_status!(app, &login.access_token, "same-rename-client", 204);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let rename_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileRename).await;
    let details: Value = serde_json::from_str(rename_entry.details.as_ref().unwrap())
        .expect("profile rename audit details should be json");
    assert_eq!(details["temporarily_invalidated_token_count"], 0);
}

#[actix_web::test]
async fn minecraft_profile_delete_unbinds_textures_keeps_wardrobe_revokes_tokens_and_writes_audit()
{
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "DeleteMe");
    let login = ygg_login!(&app, "admin@example.com", "delete-profile-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let texture_hash = texture_hash_from_property(&textures, "SKIN").to_string();

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/me/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(body["data"]["items"].as_array().unwrap().is_empty());

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // The binding left with the profile: the texture stays in the wardrobe
    // (unbound and private), so the public byte route now refuses it.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::get()
        .uri("/api/v1/me/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());
    let wardrobe_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(wardrobe_items.len(), 1);
    assert_eq!(wardrobe_items[0]["hash"], texture_hash);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "delete-profile-client"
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
    assert_eq!(
        delete_entry.entity_type,
        audit::AuditEntityType::MinecraftProfile
    );
    assert_eq!(delete_entry.entity_name.as_deref(), Some("DeleteMe"));
    let details: Value = serde_json::from_str(delete_entry.details.as_ref().unwrap())
        .expect("profile delete details should be json");
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["profile_name"], "DeleteMe");
    assert_eq!(details["deleted_texture_count"], 1);
    assert_eq!(details["revoked_token_count"], 1);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=20")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let item = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_profile_delete")
        .expect("profile delete audit entry should be listed");
    assert_eq!(
        item["presentation"]["detail"]["code"],
        "minecraft_profile_deleted"
    );
    assert_eq!(item["presentation"]["target"]["code"], "minecraft_profile");
}
