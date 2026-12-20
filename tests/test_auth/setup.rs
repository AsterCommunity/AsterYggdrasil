//! Setup, public site URL and captcha flows of the auth surface.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn auth_setup_login_me_and_logout_flow() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/check")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["initialized"], false);

    let access_token = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/check")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(status, 200, "auth check failed with body: {body}");
    assert_eq!(body["data"]["initialized"], true);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&access_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["username"], "admin");
    assert_eq!(body["data"]["role"], "admin");
}

#[actix_web::test]
async fn auth_setup_saves_public_site_url_to_runtime_config() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/setup")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin",
            "email": "admin@example.com",
            "password": "password1234",
            "public_site_url": "https://Skin.EXAMPLE.test/"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let stored = state
        .system_config()
        .find(aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key())
        .await
        .unwrap()
        .expect("public_site_url config should be stored");
    assert_eq!(stored.value, r#"["https://skin.example.test"]"#);
    // Setup saves the site URL before the first account exists, so no account wrote it.
    assert_eq!(stored.updated_by, None);
    assert_eq!(
        aster_yggdrasil::config::site_url::public_site_urls(&state.runtime_config),
        vec!["https://skin.example.test".to_string()]
    );
}

#[actix_web::test]
async fn register_skips_activation_when_activation_is_disabled() {
    let (state, mailbox) = common::setup_with_mailbox().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "false",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "direct-user",
            "email": "Direct@Example.COM",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert!(
        common::extract_cookie(&resp, "ygg-access").is_some(),
        "non-activation registration should issue session cookies"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], false);
    let user = common::accounts::account_by_identifier(&state, "direct@example.com")
        .await
        .expect("registered user should exist");
    assert_eq!(user.email(), "direct@example.com");
    assert!(!user.awaiting_activation());

    common::flush_mail_outbox(&state).await;
    assert!(mailbox.messages().is_empty());
}

#[actix_web::test]
async fn auth_captcha_policy_and_challenge_are_public() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/captcha/policy")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["enabled"], true);
    assert_eq!(body["data"]["login_required"], true);
    assert_eq!(body["data"]["register_required"], true);
    assert_eq!(body["data"]["invitation_accept_required"], true);
    assert_eq!(body["data"]["register_activation_resend_required"], true);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(
        body["data"]["challenge_id"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(body["data"]["mime"], "image/jpeg");
    assert_eq!(body["data"]["expires_in"], 120);
    assert!(
        body["data"]["image_base64"]
            .as_str()
            .is_some_and(|value| value.starts_with("data:image/jpeg;base64,"))
    );
}

#[actix_web::test]
async fn auth_captcha_blocks_password_flows_when_required() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaRequired.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present");

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234",
            "captcha_challenge_id": challenge_id,
            "captcha_answer": "definitely-wrong"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaInvalid.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "captcha-user",
            "email": "captcha@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaRequired.as_str());
}

#[actix_web::test]
async fn auth_captcha_disabled_keeps_password_flows_compatible() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "false",
    );
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "no-captcha-user",
            "email": "no-captcha@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], false);
}

#[actix_web::test]
async fn auth_captcha_respects_password_flow_switches() {
    let state = common::setup().await;
    for (key, value) in [
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
            "true",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_LOGIN_REQUIRED.key(),
            "false",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_REGISTER_REQUIRED.key(),
            "false",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED
                .key(),
            "false",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        ),
        // An activation link is mailed to a page of the public site.
        (
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://localhost:8080"]"#,
        ),
    ] {
        crate::common::apply_setting(&state, key, value);
    }
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "switch-user",
            "email": "switch@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], true);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register/resend")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "switch@example.com"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn auth_setup_accepts_localhost_http_public_site_url() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/setup")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin",
            "email": "admin@example.com",
            "password": "password1234",
            "public_site_url": "http://localhost:3000"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let stored = state
        .system_config()
        .find(aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key())
        .await
        .unwrap()
        .expect("public_site_url config should be stored");
    assert_eq!(stored.value, r#"["http://localhost:3000"]"#);
}

#[actix_web::test]
async fn auth_setup_rejects_invalid_public_site_url_before_creating_user() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/setup")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin",
            "email": "admin@example.com",
            "password": "password1234",
            "public_site_url": "https://example.com/app"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::BadRequest.as_str());
    assert!(
        common::accounts::account_by_identifier(&state, "admin")
            .await
            .is_none(),
        "a refused setup creates no account"
    );
}
