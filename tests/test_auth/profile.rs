//! Profile fields, roles and avatar media flows.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn auth_profile_defaults_and_display_name_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["profile"]["display_name"], Value::Null);
    assert_eq!(body["data"]["profile"]["avatar"]["source"], "none");
    assert_eq!(body["data"]["profile"]["avatar"]["version"], 0);
    assert_eq!(body["data"]["profile"]["avatar"]["url_512"], Value::Null);
    assert_eq!(body["data"]["profile"]["avatar"]["url_1024"], Value::Null);

    let req = crate::common::request::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": "  管理员  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["display_name"], "管理员");

    let max_name = "界".repeat(64);
    let req = crate::common::request::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": max_name }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["display_name"], "界".repeat(64));

    let too_long_name = "界".repeat(65);
    let req = crate::common::request::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": too_long_name }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::UserDisplayNameTooLong.as_str()
    );

    let req = crate::common::request::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["display_name"], Value::Null);
}

#[actix_web::test]
async fn admin_can_update_super_admin_profile_fields() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::patch()
        .uri("/api/v1/admin/users/1")
        .insert_header(("Cookie", common::access_cookie_header(&token)))
        .insert_header(common::csrf_header_for(&token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "email": "root@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], 1);
    assert_eq!(body["data"]["email"], "root@example.com");
    assert_eq!(body["data"]["role"], "admin");
    assert_eq!(body["data"]["status"], "active");
}

#[actix_web::test]
async fn admin_can_change_regular_user_role_and_status() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    let user_id = admin_create_user!(app, token, "managed", "managed@example.com", "password1234");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{user_id}"))
        .insert_header(("Cookie", common::access_cookie_header(&token)))
        .insert_header(common::csrf_header_for(&token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "role": "admin",
            "status": "disabled"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], user_id);
    assert_eq!(body["data"]["role"], "admin");
    assert_eq!(body["data"]["status"], "disabled");
}

#[actix_web::test]
async fn auth_avatar_source_gravatar_and_invalid_upload_source() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::put()
        .uri("/api/v1/auth/profile/avatar/source")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "source": "gravatar" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["avatar"]["source"], "gravatar");
    // Every account has its profile row, so a source change bumps its version from 0.
    assert_eq!(body["data"]["avatar"]["version"], 1);
    assert_eq!(
        body["data"]["avatar"]["url_512"],
        "https://www.gravatar.com/avatar/e64c7d89f26bd1972efa854d13d7dd61?d=identicon&s=512&r=g"
    );
    assert_eq!(
        body["data"]["avatar"]["url_1024"],
        "https://www.gravatar.com/avatar/e64c7d89f26bd1972efa854d13d7dd61?d=identicon&s=1024&r=g"
    );

    let req = crate::common::request::put()
        .uri("/api/v1/auth/profile/avatar/source")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "source": "upload" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AvatarSourceInvalid.as_str());

    let req = crate::common::request::put()
        .uri("/api/v1/auth/profile/avatar/source")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "source": "none" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["avatar"]["source"], "none");
    assert_eq!(body["data"]["avatar"]["url_512"], Value::Null);
}

#[actix_web::test]
async fn auth_avatar_read_rejects_missing_upload_and_invalid_size() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/profile/avatar/512")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AvatarNotFound.as_str());

    let req = crate::common::request::get()
        .uri("/api/v1/auth/profile/avatar/128")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AvatarSizeInvalid.as_str());
}

#[actix_web::test]
async fn auth_avatar_upload_validates_empty_multipart_and_serves_webp_variants() {
    let state = common::setup().await;
    let state_for_assert = state.clone();

    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let empty_boundary = "empty-avatar-boundary";
    let req = crate::common::request::post()
        .uri("/api/v1/auth/profile/avatar/upload")
        .insert_header(common::bearer_header(&token))
        .insert_header((
            "Content-Type",
            format!("multipart/form-data; boundary={empty_boundary}"),
        ))
        .set_payload(empty_multipart_body(empty_boundary))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AvatarFileRequired.as_str());

    let boundary = "avatar-boundary";
    let req = crate::common::request::post()
        .uri("/api/v1/auth/profile/avatar/upload")
        .insert_header(common::bearer_header(&token))
        .insert_header((
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        ))
        .set_payload(multipart_file_body(
            boundary,
            "avatar.png",
            "image/png",
            &png(320, 640),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["avatar"]["source"], "upload");
    assert_eq!(body["data"]["avatar"]["version"], 1);
    assert_eq!(
        body["data"]["avatar"]["url_512"],
        "/auth/profile/avatar/512?v=1"
    );
    assert_eq!(
        body["data"]["avatar"]["url_1024"],
        "/auth/profile/avatar/1024?v=1"
    );

    let stored_512 = "avatar/user/1/v1/512.webp";
    let stored_1024 = "avatar/user/1/v1/1024.webp";
    assert!(
        state_for_assert
            .texture_storage()
            .exists(stored_512)
            .await
            .unwrap()
    );
    assert!(
        state_for_assert
            .texture_storage()
            .exists(stored_1024)
            .await
            .unwrap()
    );

    let req = crate::common::request::get()
        .uri("/api/v1/auth/profile/avatar/512")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("Content-Type")
            .and_then(|value| value.to_str().ok()),
        Some("image/webp")
    );
    assert!(
        resp.headers()
            .get("Cache-Control")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .contains("immutable")
    );
    let avatar_etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("avatar response should include etag")
        .to_owned();
    let bytes = test::read_body(resp).await;
    let decoded = image::load_from_memory(&bytes)
        .expect("served avatar should decode")
        .to_rgba8();
    assert_eq!(decoded.dimensions(), (512, 512));

    let req = crate::common::request::get()
        .uri("/api/v1/auth/profile/avatar/512")
        .insert_header(common::bearer_header(&token))
        .insert_header((header::IF_NONE_MATCH, avatar_etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);

    let admin_avatar_url = format!(
        "/api/v1/admin/avatars/users/{}/1024",
        current_user_id(&app, &token).await
    );
    let req = crate::common::request::get()
        .uri(&admin_avatar_url)
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_avatar_etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("admin avatar response should include etag")
        .to_owned();
    let bytes = test::read_body(resp).await;
    let decoded = image::load_from_memory(&bytes)
        .expect("admin avatar should decode")
        .to_rgba8();
    assert_eq!(decoded.dimensions(), (1024, 1024));

    let req = crate::common::request::get()
        .uri(&admin_avatar_url)
        .insert_header(common::bearer_header(&token))
        .insert_header((header::IF_NONE_MATCH, admin_avatar_etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);

    let req = crate::common::request::put()
        .uri("/api/v1/auth/profile/avatar/source")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "source": "none" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert!(
        !state_for_assert
            .texture_storage()
            .exists(stored_512)
            .await
            .unwrap()
    );
    assert!(
        !state_for_assert
            .texture_storage()
            .exists(stored_1024)
            .await
            .unwrap()
    );

    let req = crate::common::request::get()
        .uri("/api/v1/auth/profile/avatar/512")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn admin_user_avatar_media_requires_users_scope() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(app);
    admin_create_user_with_payload(
        &app,
        &admin_token,
        serde_json::json!({
            "username": "avatar-target",
            "email": "avatar-target@example.com",
            "password": "password123"
        }),
    )
    .await;
    let (target_token, _, _) = login_session!(app, "avatar-target", "password123");

    let boundary = "avatar-scope-boundary";
    let req = crate::common::request::post()
        .uri("/api/v1/auth/profile/avatar/upload")
        .insert_header(common::bearer_header(&target_token))
        .insert_header((
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        ))
        .set_payload(multipart_file_body(
            boundary,
            "avatar.png",
            "image/png",
            &png(320, 320),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let target_user_id = current_user_id(&app, &target_token).await;
    let avatar_url = format!("/api/v1/admin/avatars/users/{target_user_id}/512");

    admin_create_user_with_payload(
        &app,
        &admin_token,
        serde_json::json!({
            "username": "users-operator",
            "email": "users-operator@example.com",
            "password": "password123",
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.permission.admin.users"]
        }),
    )
    .await;
    let (users_operator_token, _, _) = login_session!(app, "users-operator", "password123");

    admin_create_user_with_payload(
        &app,
        &admin_token,
        serde_json::json!({
            "username": "texture-operator",
            "email": "texture-operator@example.com",
            "password": "password123",
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.permission.admin.texture_library"]
        }),
    )
    .await;
    let (texture_operator_token, _, _) = login_session!(app, "texture-operator", "password123");

    admin_create_user_with_payload(
        &app,
        &admin_token,
        serde_json::json!({
            "username": "plain-user",
            "email": "plain-user@example.com",
            "password": "password123"
        }),
    )
    .await;
    let (plain_user_token, _, _) = login_session!(app, "plain-user", "password123");

    let req = crate::common::request::get()
        .uri(&avatar_url)
        .insert_header(common::bearer_header(&users_operator_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&avatar_url)
        .insert_header(common::bearer_header(&texture_operator_token))
        .to_request();
    let (status, _) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, actix_web::http::StatusCode::FORBIDDEN);

    let req = crate::common::request::get()
        .uri(&avatar_url)
        .insert_header(common::bearer_header(&plain_user_token))
        .to_request();
    let (status, _) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, actix_web::http::StatusCode::FORBIDDEN);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/users")
        .insert_header(common::bearer_header(&texture_operator_token))
        .to_request();
    let (status, _) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, actix_web::http::StatusCode::FORBIDDEN);
}
