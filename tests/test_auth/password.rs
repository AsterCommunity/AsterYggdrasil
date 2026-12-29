//! Username and password policy, forced and voluntary password change flows.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn auth_register_requires_username_at_least_four_characters() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({
            "username": "abc",
            "email": "abc@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthUsernameInvalid.as_str());
}

#[actix_web::test]
async fn auth_register_enforces_username_policy_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    for (index, username) in ["abc", "a2345678901234567", "bad.name", "bad name", "用户名"]
        .into_iter()
        .enumerate()
    {
        let req = crate::common::request::post()
            .uri("/api/v1/auth/register")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .insert_header(("Origin", TEST_BROWSER_ORIGIN))
            .set_json(serde_json::json!({
                "username": username,
                "email": format!("invalid-username-{index}@example.com"),
                "password": "password1234"
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "{username} should be rejected");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], AsterErrorCode::AuthUsernameInvalid.as_str());
    }

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({
            "username": "user-name_123456",
            "email": "user-name-123456@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn auth_register_requires_password_at_least_eight_characters() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({
            "username": "shortpass",
            "email": "shortpass@example.com",
            "password": "1234567"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasswordPolicyFailed.as_str()
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({
            "username": "eightpass",
            "email": "eightpass@example.com",
            "password": "12345678"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn auth_register_enforces_password_policy_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    for (username, password) in [
        ("pwshort", "1234567".to_string()),
        ("pwlong", "a".repeat(129)),
    ] {
        let req = crate::common::request::post()
            .uri("/api/v1/auth/register")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .insert_header(("Origin", TEST_BROWSER_ORIGIN))
            .set_json(serde_json::json!({
                "username": username,
                "email": format!("{username}@example.com"),
                "password": password
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "{username} should be rejected");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(
            body["code"],
            AsterErrorCode::AuthPasswordPolicyFailed.as_str()
        );
    }

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({
            "username": "pwboundary",
            "email": "pwboundary@example.com",
            "password": "a".repeat(128)
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn admin_create_user_uses_auth_username_and_password_policy() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/users")
        .insert_header(("Cookie", common::access_cookie_header(&token)))
        .insert_header(common::csrf_header_for(&token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin.created",
            "email": "admin-created@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthUsernameInvalid.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/admin/users")
        .insert_header(("Cookie", common::access_cookie_header(&token)))
        .insert_header(common::csrf_header_for(&token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin-created",
            "email": "admin-created@example.com",
            "password": "a".repeat(129)
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasswordPolicyFailed.as_str()
    );
}

#[actix_web::test]
async fn forced_password_change_login_restricts_session_until_password_is_changed() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let (status, body) = admin_create_user_with_body!(
        app,
        admin_token,
        &serde_json::json!({
            "username": "forced-user",
            "email": "forced-user@example.com",
            "password": "password1234",
            "must_change_password": true
        })
    );
    assert_eq!(status, 201);
    assert_eq!(body["data"]["user"]["must_change_password"], true);
    assert!(body["data"].get("generated_password").is_none());

    let (status, body, access, refresh, csrf) =
        login_session_with_body!(app, "forced-user", "password1234");
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "password_change_required");
    let access = access.expect("forced login should issue access cookie");
    let refresh = refresh.expect("forced login should issue refresh cookie");
    let csrf = csrf.expect("forced login should issue csrf cookie");
    let (_, restriction) = live_session(&state, &access)
        .await
        .expect("the forced sign-in's session is live");
    assert_eq!(restriction, Restriction::MustChangePassword);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], true);
    assert_eq!(body["data"]["session_status"], "password_change_required");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/sessions")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasswordChangeRequired.as_str()
    );

    // The restricted session cannot finish an access review: the password change comes first.
    let req = crate::common::request::post()
        .uri("/api/v1/auth/access-review/finish")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasswordChangeRequired.as_str()
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .insert_header(common::csrf_header_for(&refresh))
        .to_request();
    let resp = test::call_service(&app, req).await;
    // A refresh keeps the session's restriction (Forge sessions), so it is allowed and the
    // rotated session is still limited to the password change.
    assert_eq!(resp.status(), 200);
    let rotated_access =
        common::extract_cookie(&resp, "ygg-access").expect("rotated access cookie missing");
    let (_, restriction) = live_session(&state, &rotated_access)
        .await
        .expect("the rotated session is live");
    assert_eq!(restriction, Restriction::MustChangePassword);

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "wrong-password",
            "new_password": "newpassword1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCredentialsFailed.as_str());

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], true);

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "newpassword1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let new_access =
        common::extract_cookie(&resp, "ygg-access").expect("new access cookie missing");
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["status"], "authenticated");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&new_access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], false);
    assert_eq!(body["data"]["session_status"], "authenticated");
}

#[actix_web::test]
async fn forced_password_change_token_can_logout() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(app);

    let (status, _) = admin_create_user_with_body!(
        app,
        admin_token,
        &serde_json::json!({
            "username": "forced-logout",
            "email": "forced-logout@example.com",
            "password": "password1234",
            "must_change_password": true
        })
    );
    assert_eq!(status, 201);

    let (status, _, access, refresh, csrf) =
        login_session_with_body!(app, "forced-logout", "password1234");
    assert_eq!(status, 200);
    let access = access.expect("forced login should issue access cookie");
    let refresh = refresh.expect("forced login should issue refresh cookie");
    let csrf = csrf.expect("forced login should issue csrf cookie");

    let req = crate::common::request::post()
        .uri("/api/v1/auth/logout")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(&access, &refresh, &csrf),
        ))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .insert_header(common::csrf_header_for(&refresh))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
}

#[actix_web::test]
async fn admin_create_user_can_generate_temporary_password_without_leaking_audit_details() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let (status, body) = admin_create_user_with_body!(
        app,
        admin_token,
        &serde_json::json!({
            "username": "generated-user",
            "email": "generated-user@example.com"
        })
    );
    assert_eq!(status, 201);
    let generated_password = body["data"]["generated_password"]
        .as_str()
        .expect("create response should include generated password")
        .to_string();
    assert_generated_password_policy(&generated_password);
    assert_eq!(body["data"]["user"]["must_change_password"], true);

    let user = common::accounts::account_by_identifier(&state, "generated-user")
        .await
        .expect("generated user should exist");
    assert!(user.must_change_password());

    {
        let state = state.clone();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit = common::audit_entries(
        &state,
        aster_yggdrasil::services::ops::audit::AuditAction::AdminCreateUser,
    )
    .await
    .into_iter()
    .find(|entry| entry.entity_name.as_deref() == Some("generated-user"))
    .expect("admin create user audit should exist");
    let details = audit.details.unwrap_or_default();
    assert!(details.contains("\"temporary_password_generated\":true"));
    assert!(details.contains("\"must_change_password\":true"));
    assert!(!details.contains(&generated_password));
    assert!(!details.contains("\"generated_password\""));

    let (status, body, _access, _refresh, _csrf) =
        login_session_with_body!(app, "generated-user", &generated_password);
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "password_change_required");
}

#[actix_web::test]
async fn admin_can_require_and_clear_a_password_change() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let (status, body) = admin_create_user_with_body!(
        app,
        admin_token,
        &serde_json::json!({
            "username": "toggle-user",
            "email": "toggle-user@example.com",
            "password": "password1234"
        })
    );
    assert_eq!(status, 201);
    assert!(body["data"].get("generated_password").is_none());
    let user_id = body["data"]["user"]["id"]
        .as_i64()
        .expect("created user should include id");

    let patch = |must_change_password: bool| {
        crate::common::request::patch()
            .uri(&format!("/api/v1/admin/users/{user_id}"))
            .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
            .insert_header(common::csrf_header_for(&admin_token))
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({ "must_change_password": must_change_password }))
            .to_request()
    };
    let resp = test::call_service(&app, patch(true)).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], true);

    let (status, body, _access, _refresh, _csrf) =
        login_session_with_body!(app, "toggle-user", "password1234");
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "password_change_required");

    // An administrator clears the requirement again (Forge's waiver): the next sign-in is a
    // full session.
    let resp = test::call_service(&app, patch(false)).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], false);
    let user = common::accounts::account_by_id(&state, user_id)
        .await
        .expect("the user still exists");
    assert!(!user.must_change_password(), "the requirement is cleared");
    let (status, body, _access, _refresh, _csrf) =
        login_session_with_body!(app, "toggle-user", "password1234");
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "authenticated");
}

#[actix_web::test]
async fn auth_change_password_enforces_new_password_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let (mut access, _refresh, _) = login_session!(app, "admin", "password1234");

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "1234567"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "12345678"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    access = common::extract_cookie(&resp, "ygg-access").expect("new access cookie missing");
    let csrf = common::extract_cookie(&resp, "ygg-csrf").expect("new csrf cookie missing");

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .set_json(serde_json::json!({
            "current_password": "12345678",
            "new_password": "a".repeat(129)
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .set_json(serde_json::json!({
            "current_password": "12345678",
            "new_password": "b".repeat(128)
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn concurrent_password_changes_abort_the_stale_one() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, _csrf) = login_session!(app, "admin", "password1234");

    // The scheduler decides whether the loser verifies before or after the
    // winner commits. Before: it must notice at commit that the verified
    // credentials changed (`auth.token_invalid`, or `auth.sign_in_again` once the winner moved
    // the session version). After: the old password no
    // longer verifies (`auth.credentials_failed`). Either way it must never
    // overwrite the winner.
    let change = |new_password: &'static str| {
        crate::common::request::put()
            .uri("/api/v1/auth/password")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .insert_header(("Cookie", common::access_cookie_header(&access)))
            .insert_header(common::csrf_header_for(&access))
            .set_json(serde_json::json!({
                "current_password": "password1234",
                "new_password": new_password
            }))
            .to_request()
    };
    let (first, second) = tokio::join!(
        test::call_service(&app, change("first-new-password")),
        test::call_service(&app, change("second-new-password")),
    );
    let (winner_password, loser_password, loser) = match (first.status(), second.status()) {
        (status, _) if status == 200 => ("first-new-password", "second-new-password", second),
        (_, status) if status == 200 => ("second-new-password", "first-new-password", first),
        other => panic!("exactly one concurrent change must succeed: {other:?}"),
    };
    assert_ne!(
        loser.status(),
        200,
        "exactly one concurrent change must succeed"
    );
    let body: Value = test::read_body_json(loser).await;
    assert!(
        body["code"] == AsterErrorCode::AuthTokenInvalid.as_str()
            || body["code"] == AsterErrorCode::AuthSignInAgain.as_str()
            || body["code"] == AsterErrorCode::AuthCredentialsFailed.as_str(),
        "unexpected loser answer: {body}"
    );

    let (status, ..) = login_session_with_body!(app, "admin", winner_password);
    assert_eq!(status, 200, "the stored password is the winning change");
    for password in ["password1234", loser_password] {
        let req = crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({ "identifier": "admin", "password": password }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 401, "{password} no longer signs in");
    }
    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "the change ended the old session");
}

#[actix_web::test]
async fn auth_change_password_needs_the_current_password_only_when_the_account_has_one() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let (access, _refresh, _) = login_session!(app, "admin", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["has_password"], true);

    // An account that has a password needs the current one, whether the field is omitted or
    // explicitly null.
    for request in [
        serde_json::json!({ "new_password": "12345678" }),
        serde_json::json!({ "current_password": null, "new_password": "12345678" }),
    ] {
        let req = crate::common::request::put()
            .uri("/api/v1/auth/password")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .insert_header(("Cookie", common::access_cookie_header(&access)))
            .insert_header(common::csrf_header_for(&access))
            .set_json(request)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(
            body["code"],
            AsterErrorCode::AuthCurrentPasswordRequired.as_str()
        );
    }

    // A blank current_password is refused by the request validation before the service.
    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "   ",
            "new_password": "12345678"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::ValidationFieldRequired.as_str()
    );

    // Nothing was written: the original password still signs in.
    let (status, body, _access, _refresh, _csrf) =
        login_session_with_body!(app, "admin", "password1234");
    assert_eq!(status, 200, "{body}");
}

#[actix_web::test]
async fn auth_register_rejects_invalid_email_with_its_code() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({
            "username": "emailcheck",
            "email": "not-an-email",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthEmailInvalid.as_str());
}
