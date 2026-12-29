#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built JSON bodies with known shapes."
)]

use crate::{
    YggLogin, common, png_texture_with_color, publish_test_library_texture, setup_yggdrasil,
    texture_multipart_body,
};
use actix_web::test;
use aster_yggdrasil::services::ops::audit;
use serde_json::Value;

#[actix_web::test]
async fn admin_user_groups_crud_assigns_members_and_falls_back_to_the_default() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let admin_id = common::accounts::account_by_identifier(&state, "admin")
        .await
        .expect("the setup administrator exists")
        .id();

    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let listed: Value = test::read_body_json(resp).await;
    let groups = listed["data"].as_array().expect("groups array");
    assert_eq!(groups.len(), 1);
    let default_id = groups[0]["id"].as_i64().unwrap();
    assert_eq!(groups[0]["is_default"], true);
    assert_eq!(groups[0]["max_profiles"], 0);
    assert_eq!(groups[0]["max_textures"], 0);
    assert_eq!(groups[0]["member_count"], 1);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_user: Value = test::read_body_json(resp).await;
    assert_eq!(admin_user["data"]["group_id"], default_id);
    assert_eq!(
        admin_user["data"]["group_name"],
        groups[0]["name"].as_str().unwrap()
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "VIP",
            "max_profiles": 2,
            "max_textures": 3
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: Value = test::read_body_json(resp).await;
    let group_id = created["data"]["id"].as_i64().unwrap();
    assert_eq!(created["data"]["is_default"], false);
    assert_eq!(created["data"]["max_profiles"], 2);
    assert_eq!(created["data"]["max_textures"], 3);
    assert_eq!(created["data"]["member_count"], 0);

    // Names compare ignoring letter case and form.
    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "vip",
            "max_profiles": 1,
            "max_textures": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.name_taken");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{group_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "VIP 2",
            "max_profiles": 5,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated: Value = test::read_body_json(resp).await;
    assert_eq!(updated["data"]["name"], "VIP 2");
    assert_eq!(updated["data"]["max_profiles"], 5);
    assert_eq!(updated["data"]["max_textures"], 0);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": group_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let assigned: Value = test::read_body_json(resp).await;
    assert_eq!(assigned["data"]["group_id"], group_id);
    assert_eq!(assigned["data"]["group_name"], "VIP 2");

    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let listed: Value = test::read_body_json(resp).await;
    let groups = listed["data"].as_array().unwrap();
    let default_group = groups
        .iter()
        .find(|group| group["is_default"] == true)
        .expect("default group listed");
    assert_eq!(default_group["member_count"], 0);
    let vip = groups
        .iter()
        .find(|group| group["id"] == group_id)
        .expect("assigned group listed");
    assert_eq!(vip["member_count"], 1);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": 999_999 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.not_found");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/user-groups/{default_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.default_protected");

    // A group with members cannot be deleted.
    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/user-groups/{group_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.not_empty");

    // Moving the member back to the default group empties it and allows deletion.
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": default_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/user-groups/{group_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let deleted: Value = test::read_body_json(resp).await;
    assert_eq!(deleted["data"]["id"], group_id);

    let created_audit =
        common::audit_entries(&state, audit::AuditAction::AdminCreateUserGroup).await;
    assert_eq!(created_audit.len(), 1);
    assert_eq!(
        created_audit[0].entity_type,
        audit::AuditEntityType::UserGroup
    );
    assert_eq!(created_audit[0].entity_id, Some(group_id));
    assert_eq!(created_audit[0].entity_name.as_deref(), Some("VIP"));
    let created_details: Value =
        serde_json::from_str(created_audit[0].details.as_deref().unwrap()).unwrap();
    assert_eq!(created_details["max_profiles"], 2);
    assert_eq!(created_details["max_textures"], 3);
    assert_eq!(created_details["is_default"], false);

    let updated_audit =
        common::audit_entries(&state, audit::AuditAction::AdminUpdateUserGroup).await;
    assert_eq!(updated_audit.len(), 1);
    assert_eq!(updated_audit[0].entity_name.as_deref(), Some("VIP 2"));
    let updated_details: Value =
        serde_json::from_str(updated_audit[0].details.as_deref().unwrap()).unwrap();
    assert_eq!(updated_details["max_profiles"], 5);
    assert_eq!(updated_details["max_textures"], 0);

    let deleted_audit =
        common::audit_entries(&state, audit::AuditAction::AdminDeleteUserGroup).await;
    assert_eq!(deleted_audit.len(), 1);
    assert_eq!(deleted_audit[0].entity_id, Some(group_id));
    assert_eq!(deleted_audit[0].entity_name.as_deref(), Some("VIP 2"));
    let deleted_details: Value =
        serde_json::from_str(deleted_audit[0].details.as_deref().unwrap()).unwrap();
    assert_eq!(deleted_details["is_default"], false);
    assert_eq!(deleted_details["member_count"], 0);
}

#[actix_web::test]
async fn profile_quota_blocks_new_profiles_and_zero_is_unlimited() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let admin_id = common::accounts::account_by_identifier(&state, "admin")
        .await
        .unwrap()
        .id();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Two Profiles",
            "max_profiles": 2,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let group_body: Value = test::read_body_json(resp).await;
    let group_id = group_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": group_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    create_profile!(app, &admin_access, "QuotaOne");
    create_profile!(app, &admin_access, "QuotaTwo");

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "QuotaThree" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.limit_exceeded");

    // Raising the group's limit to 0 (unlimited) admits the next profile.
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{group_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "max_profiles": 0 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    create_profile!(app, &admin_access, "QuotaThree");
}

#[actix_web::test]
async fn auth_me_reports_remaining_profile_and_texture_quotas() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let admin_id = common::accounts::account_by_identifier(&state, "admin")
        .await
        .unwrap()
        .id();

    // Unlimited by default: remaining stays null.
    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let me: Value = test::read_body_json(resp).await;
    let quotas = &me["data"]["quotas"];
    assert_eq!(quotas["max_profiles"], 0);
    assert_eq!(quotas["max_textures"], 0);
    assert_eq!(quotas["used_profiles"], 0);
    assert_eq!(quotas["used_textures"], 0);
    assert!(quotas["remaining_profiles"].is_null());
    assert!(quotas["remaining_textures"].is_null());

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Quota Visible",
            "max_profiles": 2,
            "max_textures": 2
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let group_body: Value = test::read_body_json(resp).await;
    let group_id = group_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": group_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    create_profile!(app, &admin_access, "QuotaVisible");
    let skin = png_texture_with_color(64, 64, image::Rgba([11, 22, 33, 255]));
    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &skin);
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let me: Value = test::read_body_json(resp).await;
    let quotas = &me["data"]["quotas"];
    assert_eq!(quotas["max_profiles"], 2);
    assert_eq!(quotas["max_textures"], 2);
    assert_eq!(quotas["used_profiles"], 1);
    assert_eq!(quotas["used_textures"], 1);
    assert_eq!(quotas["remaining_profiles"], 1);
    assert_eq!(quotas["remaining_textures"], 1);

    create_profile!(app, &admin_access, "QuotaVisibleTwo");
    let skin_two = png_texture_with_color(64, 64, image::Rgba([44, 55, 66, 255]));
    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &skin_two);
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let me: Value = test::read_body_json(resp).await;
    let quotas = &me["data"]["quotas"];
    assert_eq!(quotas["used_profiles"], 2);
    assert_eq!(quotas["used_textures"], 2);
    assert_eq!(quotas["remaining_profiles"], 0);
    assert_eq!(quotas["remaining_textures"], 0);

    // Zero limits mean unlimited and flip remaining back to null.
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{group_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "max_profiles": 0, "max_textures": 0 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let me: Value = test::read_body_json(resp).await;
    let quotas = &me["data"]["quotas"];
    assert_eq!(quotas["max_profiles"], 0);
    assert_eq!(quotas["max_textures"], 0);
    assert!(quotas["remaining_profiles"].is_null());
    assert!(quotas["remaining_textures"].is_null());
}

#[actix_web::test]
async fn texture_quota_applies_to_wardrobe_launcher_and_library_copy_without_counting_reuse() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let admin_id = common::accounts::account_by_identifier(&state, "admin")
        .await
        .unwrap()
        .id();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "One Texture",
            "max_profiles": 0,
            "max_textures": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let group_body: Value = test::read_body_json(resp).await;
    let group_id = group_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{admin_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": group_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let first_skin = png_texture_with_color(64, 64, image::Rgba([1, 2, 3, 255]));
    let second_skin = png_texture_with_color(64, 64, image::Rgba([4, 5, 6, 255]));
    let third_skin = png_texture_with_color(64, 64, image::Rgba([7, 8, 9, 255]));

    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &first_skin);
    assert_eq!(resp.status(), 200);
    let uploaded: Value = test::read_body_json(resp).await;
    let wardrobe_texture_id = uploaded["data"]["id"].as_i64().unwrap();

    // Re-uploading identical content reuses the existing row and does not consume quota.
    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &first_skin);
    assert_eq!(resp.status(), 200);

    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &second_skin);
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.limit_exceeded");

    let profile_id = create_profile!(app, &admin_access, "QuotaLauncher");
    // The single profile is selected automatically by authenticate, so the launcher token already
    // names it; refresh with an explicit selectedProfile would be refused.
    let login = ygg_login!(app, "admin@example.com", "quota-launcher");
    // Launcher upload of the same content reuses the owned texture without consuming quota.
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("default"),
        &first_skin
    );
    assert_eq!(resp.status(), 204);

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("default"),
        &third_skin
    );
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], "ForbiddenOperationException");
    assert_eq!(body["errorMessage"], "Texture upload limit reached.");

    // Deleting the owned texture frees the quota slot.
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{wardrobe_texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &second_skin);
    assert_eq!(resp.status(), 200);

    // The library copy path enforces the same quota for another account.
    let publisher_access = register_user!(app, "quotapub", "quota-pub@example.com", "password1234");
    let (first_public, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "QuotaPublicOne",
        image::Rgba([21, 22, 23, 255]),
    )
    .await;
    let (second_public, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "QuotaPublicTwo",
        image::Rgba([31, 32, 33, 255]),
    )
    .await;
    let consumer_access = register_user!(
        app,
        "quotaconsumer",
        "quota-consumer@example.com",
        "password1234"
    );
    let consumer_id = common::accounts::account_by_identifier(&state, "quotaconsumer")
        .await
        .expect("the consumer exists")
        .id();
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{consumer_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "user_group_id": group_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/me/wardrobe/textures/{first_public}/copy"))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "Copy One" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Copying the same published texture again reuses the existing wardrobe asset without
    // consuming another quota slot.
    let req = crate::common::request::post()
        .uri(&format!("/api/v1/me/wardrobe/textures/{first_public}/copy"))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "Copy One Again" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{second_public}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "Copy Two" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.limit_exceeded");
}

#[actix_web::test]
async fn default_group_quotas_are_editable_and_bound_accounts_without_explicit_group() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let listed: Value = test::read_body_json(resp).await;
    let default_id = listed["data"][0]["id"].as_i64().unwrap();
    assert_eq!(listed["data"][0]["is_default"], true);
    assert_eq!(listed["data"][0]["max_profiles"], 0);
    assert_eq!(listed["data"][0]["max_textures"], 0);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{default_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "max_profiles": 1,
            "max_textures": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated: Value = test::read_body_json(resp).await;
    assert_eq!(updated["data"]["is_default"], true);
    assert_eq!(updated["data"]["max_profiles"], 1);
    assert_eq!(updated["data"]["max_textures"], 1);

    // The admin account has no explicit membership and resolves to the default group.
    create_profile!(app, &admin_access, "DefaultOne");
    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "DefaultTwo" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.limit_exceeded");

    let first = png_texture_with_color(64, 64, image::Rgba([41, 42, 43, 255]));
    let second = png_texture_with_color(64, 64, image::Rgba([51, 52, 53, 255]));
    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &first);
    assert_eq!(resp.status(), 200);
    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &second);
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.limit_exceeded");

    // Setting both quotas back to 0 lifts both limits.
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{default_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    create_profile!(app, &admin_access, "DefaultTwo");
    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &second);
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn group_validation_boundaries_and_missing_resources() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);

    // Missing groups answer the stable not-found code on every read and write route.
    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups/999999")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.not_found");
    let req = crate::common::request::patch()
        .uri("/api/v1/admin/user-groups/999999")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "Ghost" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.not_found");
    let req = crate::common::request::delete()
        .uri("/api/v1/admin/user-groups/999999")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.not_found");

    // Whitespace-only names are invalid after trimming.
    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "   ",
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.name_invalid");

    // A name is trimmed and the 64-character boundary is accepted; 65 is rejected.
    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "  Spacey  ",
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["name"], "Spacey");

    let name_64 = "G".repeat(64);
    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": name_64,
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let name_65 = "G".repeat(65);
    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": name_65,
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    // Renaming a group onto another group's name (ignoring case) is refused.
    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Alpha",
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let alpha: Value = test::read_body_json(resp).await;
    let alpha_id = alpha["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Beta",
            "max_profiles": 0,
            "max_textures": 0
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let beta: Value = test::read_body_json(resp).await;
    let beta_id = beta["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{beta_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "alpha" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.name_taken");

    // Quota inputs must fit the storage integer: overflow and negative values are rejected.
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "max_profiles": 9_223_372_036_854_775_808_u64
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_group.quota_invalid");
    // Nothing was written by the refused update.
    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/user-groups/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let alpha_now: Value = test::read_body_json(resp).await;
    assert_eq!(alpha_now["data"]["name"], "Alpha");
    assert_eq!(alpha_now["data"]["max_profiles"], 0);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/user-groups/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "max_profiles": -1 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn group_routes_require_authentication_and_the_users_scope() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups")
        .to_request();
    assert_service_status!(app, req, 401);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/users")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "username": "groupop",
            "email": "groupop@example.com",
            "password": "password1234",
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.permission.admin.users"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let users_operator = login_user!(app, "groupop", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&users_operator))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&users_operator))
        .set_json(serde_json::json!({
            "name": "Operator Group",
            "max_profiles": 1,
            "max_textures": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/users")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "username": "overviewop",
            "email": "overviewop@example.com",
            "password": "password1234",
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.permission.admin.overview"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let overview_operator = login_user!(app, "overviewop", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&overview_operator))
        .to_request();
    assert_service_status!(app, req, 403);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/user-groups")
        .insert_header(common::bearer_header(&overview_operator))
        .set_json(serde_json::json!({
            "name": "Forbidden Group",
            "max_profiles": 1,
            "max_textures": 1
        }))
        .to_request();
    assert_service_status!(app, req, 403);
}
