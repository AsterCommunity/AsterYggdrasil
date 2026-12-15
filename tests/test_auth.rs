//! Integration tests for local auth routes.

#[macro_use]
mod common;

use actix_web::{body::MessageBody, cookie_0_18::SameSite, http::header, test};
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::config::branding::DEFAULT_BRANDING_TITLE;
use aster_yggdrasil::db::repository::{
    auth_session_repo, contact_verification_token_repo, passkey_repo, user_repo,
};
use aster_yggdrasil::entities::{auth_session, contact_verification_token, passkey};
use aster_yggdrasil::types::{
    auth::TokenType, auth::VerificationChannel, auth::VerificationPurpose,
    passkey::StoredPasskeyCredential, user::UserRole, user::UserStatus,
};
use base64::Engine as _;
use chrono::{Duration, Utc};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set};
use serde_json::Value;
use std::io::Cursor;
use webauthn_authenticator_rs::prelude::{Url, WebauthnAuthenticator};
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};
use webauthn_rs_proto::{AllowCredentials, Mediation, ResidentKeyRequirement};

const TEST_BROWSER_ORIGIN: &str = "http://localhost:8080";

fn decode_test_claims(
    token: &str,
    expected: aster_forge_auth::AuthTokenType,
) -> aster_yggdrasil::services::auth::local::AuthenticatedClaims {
    aster_yggdrasil::services::auth::local::verify_typed_token(
        token,
        "test-secret-key-for-integration-tests",
        expected,
    )
    .expect("test token should verify")
}

macro_rules! login_session {
    ($app:expr, $identifier:expr, $password:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "identifier": $identifier,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "login should return 200");
        let access = common::extract_cookie(&resp, "aster_access").expect("access cookie missing");
        let refresh =
            common::extract_cookie(&resp, "aster_refresh").expect("refresh cookie missing");
        let csrf = common::extract_cookie(&resp, "aster_csrf").expect("csrf cookie missing");
        (access, refresh, csrf)
    }};
}

macro_rules! login_session_with_body {
    ($app:expr, $identifier:expr, $password:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "identifier": $identifier,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        let status = resp.status();
        let access = common::extract_cookie(&resp, "aster_access");
        let refresh = common::extract_cookie(&resp, "aster_refresh");
        let csrf = common::extract_cookie(&resp, "aster_csrf");
        let body: Value = test::read_body_json(resp).await;
        (status, body, access, refresh, csrf)
    }};
}

macro_rules! admin_create_user_with_body {
    ($app:expr, $admin_token:expr, $payload:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/admin/users")
            .insert_header(("Cookie", common::access_cookie_header(&$admin_token)))
            .insert_header(common::csrf_header_for(&$admin_token))
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json($payload)
            .to_request();
        let resp = test::call_service(&$app, req).await;
        let status = resp.status();
        let body: Value = test::read_body_json(resp).await;
        (status, body)
    }};
}

async fn admin_create_user_with_payload<S, B, E>(
    app: &S,
    admin_token: &str,
    payload: serde_json::Value,
) -> Value
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = test::TestRequest::post()
        .uri("/api/v1/admin/users")
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(payload)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 201, "admin create user should return 201");
    test::read_body_json(resp).await
}

async fn current_user_id<S, B, E>(app: &S, access_token: &str) -> i64
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(access_token))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    body["data"]["id"]
        .as_i64()
        .expect("current user id should exist")
}

fn access_and_csrf_cookie_header(access_token: &str, csrf_token: &str) -> String {
    format!("aster_access={access_token}; aster_csrf={csrf_token}")
}

fn extract_password_reset_token(message: &aster_forge_mail::MailMessage) -> String {
    common::extract_token_from_mail_message(message, "/app/reset-password?token=")
        .expect("password reset link missing from mail body")
}

fn configure_passkey_public_site_url(state: &aster_yggdrasil::runtime::AppState) {
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://localhost:8080"]"#,
        ));
}

async fn admin_user_id<C: sea_orm::ConnectionTrait>(db: &C) -> i64 {
    aster_yggdrasil::db::repository::user_repo::find_by_username(db, "admin")
        .await
        .expect("admin lookup should succeed")
        .expect("admin user should exist")
        .id
}

fn assert_generated_password_policy(password: &str) {
    assert!(
        password.len() >= 24,
        "generated password should be at least 24 bytes"
    );
    assert!(
        password.chars().any(|c| c.is_ascii_uppercase()),
        "generated password should include uppercase ASCII"
    );
    assert!(
        password.chars().any(|c| c.is_ascii_lowercase()),
        "generated password should include lowercase ASCII"
    );
    assert!(
        password.chars().any(|c| c.is_ascii_digit()),
        "generated password should include an ASCII digit"
    );
    assert!(
        password
            .chars()
            .any(|c| "!@#$%^&*-_+=".chars().any(|symbol| symbol == c)),
        "generated password should include an allowed symbol"
    );
}

async fn register_test_passkey<S, B, E>(
    app: &S,
    access_token: &str,
    csrf_token: &str,
    name: &str,
) -> (SoftPasskey, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/register/start")
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(access_token, csrf_token),
        ))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "name": name }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let start_body: Value = test::read_body_json(resp).await;
    let flow_id = start_body["data"]["flow_id"]
        .as_str()
        .expect("registration flow id should exist")
        .to_string();
    let mut challenge = serde_json::from_value::<CreationChallengeResponse>(
        start_body["data"]["public_key"].clone(),
    )
    .expect("registration challenge should deserialize");
    let selection = challenge
        .public_key
        .authenticator_selection
        .as_ref()
        .expect("registration should include authenticator selection");
    assert_eq!(
        selection.resident_key,
        Some(ResidentKeyRequirement::Required)
    );
    assert!(selection.require_resident_key);

    let selection = challenge
        .public_key
        .authenticator_selection
        .as_mut()
        .expect("registration should include authenticator selection");
    selection.resident_key = Some(ResidentKeyRequirement::Discouraged);
    selection.require_resident_key = false;

    let mut softpasskey = SoftPasskey::new(true);
    let credential = softpasskey
        .do_registration(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey registration should succeed");
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/register/finish")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(common::csrf_header(csrf_token))
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(access_token, csrf_token),
        ))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "flow_id": flow_id,
            "credential": credential,
        }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let passkey_body: Value = test::read_body_json(resp).await;

    (softpasskey, passkey_body["data"].clone())
}

async fn passkey_login_start<S, B, E>(
    app: &S,
    identifier: Option<&str>,
) -> (String, RequestChallengeResponse)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let payload = match identifier {
        Some(identifier) => serde_json::json!({ "identifier": identifier }),
        None => serde_json::json!({}),
    };
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(payload)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let start_body: Value = test::read_body_json(resp).await;
    let flow_id = start_body["data"]["flow_id"]
        .as_str()
        .expect("login flow id should exist")
        .to_string();
    let challenge = serde_json::from_value::<RequestChallengeResponse>(
        start_body["data"]["public_key"].clone(),
    )
    .expect("login challenge should deserialize");
    (flow_id, challenge)
}

async fn conditional_passkey_login_start<S, B, E>(app: &S) -> (String, RequestChallengeResponse)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "conditional": true }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let start_body: Value = test::read_body_json(resp).await;
    let flow_id = start_body["data"]["flow_id"]
        .as_str()
        .expect("conditional login flow id should exist")
        .to_string();
    let challenge = serde_json::from_value::<RequestChallengeResponse>(
        start_body["data"]["public_key"].clone(),
    )
    .expect("conditional login challenge should deserialize");
    (flow_id, challenge)
}

async fn passkey_login_finish<S, B, E>(
    app: &S,
    flow_id: &str,
    credential: Value,
) -> actix_web::dev::ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/login/finish")
        .insert_header(("User-Agent", "AsterYggdrasil Passkey Test/1.0"))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "flow_id": flow_id,
            "credential": credential,
        }))
        .to_request();
    test::call_service(app, req).await
}

fn allow_test_passkey_credential(
    mut challenge: RequestChallengeResponse,
    stored_passkey: &passkey::Model,
) -> (RequestChallengeResponse, uuid::Uuid) {
    let credential_id = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(stored_passkey.credential_id.as_bytes())
        .expect("stored credential id should decode");
    let user_handle =
        uuid::Uuid::parse_str(&stored_passkey.user_handle).expect("user handle should parse");
    challenge.public_key.allow_credentials = vec![AllowCredentials {
        type_: "public-key".to_string(),
        id: credential_id,
        transports: None,
    }];
    (challenge, user_handle)
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([24, 96, 160, 255]));
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("test png should encode");
    bytes
}

fn multipart_file_body(
    boundary: &str,
    file_name: &str,
    content_type: &str,
    bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn empty_multipart_body(boundary: &str) -> Vec<u8> {
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nno file here\r\n--{boundary}--\r\n"
    )
    .into_bytes()
}

#[actix_web::test]
async fn auth_setup_login_me_and_logout_flow() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/check")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["initialized"], false);

    let access_token = setup_admin!(app);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/check")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(status, 200, "auth check failed with body: {body}");
    assert_eq!(body["data"]["initialized"], true);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = test::TestRequest::get()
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

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/setup")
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
    assert_eq!(stored.updated_by, Some(1));
    assert_eq!(
        state
            .runtime_config
            .get(aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key())
            .as_deref(),
        Some(r#"["https://skin.example.test"]"#)
    );
}

#[actix_web::test]
async fn register_with_activation_requires_email_confirmation_before_login() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        ));
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://localhost:8080"]"#,
        ));
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "pending-user",
            "email": "pending@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert!(
        common::extract_cookie(&resp, "aster_access").is_none(),
        "pending activation registration must not issue access cookie"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], true);

    let user = user_repo::find_by_email(state.writer_db(), "pending@example.com")
        .await
        .unwrap()
        .unwrap();
    assert!(user.email_verified_at.is_none());

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "pending@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthPendingActivation.as_str());

    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let message = sender
        .last_message()
        .expect("activation email should be delivered");
    let token = common::extract_token_from_mail_message(&message, "token=")
        .expect("activation mail should contain token");

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/contact-verification/confirm?token={}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);

    let verified = user_repo::find_by_email(state.writer_db(), "pending@example.com")
        .await
        .unwrap()
        .unwrap();
    assert!(verified.email_verified_at.is_some());

    let access = login_user!(app, "pending@example.com", "password1234");
    assert!(!access.is_empty());
}

#[actix_web::test]
async fn register_skips_activation_when_activation_is_disabled() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "false",
        ));
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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
        common::extract_cookie(&resp, "aster_access").is_some(),
        "non-activation registration should issue session cookies"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], false);
    let user = user_repo::find_by_email(state.writer_db(), "direct@example.com")
        .await
        .unwrap()
        .expect("registered user should exist");
    assert_eq!(user.email, "direct@example.com");
    assert!(user.email_verified_at.is_some());

    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    assert!(sender.messages().is_empty());
}

#[actix_web::test]
async fn auth_captcha_policy_and_challenge_are_public() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
            "true",
        ));
    let app = create_test_app!(state);

    let req = test::TestRequest::get()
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

    let req = test::TestRequest::post()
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
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
            "true",
        ));
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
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

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present");

    let req = test::TestRequest::post()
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

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "false",
        ));
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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
    ] {
        state
            .runtime_config
            .values()
            .apply(common::system_config_model(key, value));
    }
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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

    let req = test::TestRequest::post()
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
async fn register_activation_resend_is_generic_and_respects_cooldown() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        ));
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
                .key(),
            "3600",
        ));
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);
    admin_create_user!(
        app,
        admin_token,
        "active-user",
        "active@example.com",
        "password1234"
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "cooldown-user",
            "email": "cooldown@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;

    let resend = |identifier: &str| {
        test::TestRequest::post()
            .uri("/api/v1/auth/register/resend")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({ "identifier": identifier }))
            .to_request()
    };

    for identifier in [
        "missing@example.com",
        "active@example.com",
        "cooldown@example.com",
    ] {
        let resp = test::call_service(&app, resend(identifier)).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(
            body["data"]["message"],
            "If the account can be reactivated, an activation email will be sent"
        );
    }

    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    assert_eq!(
        sender.messages().len(),
        1,
        "cooldown resend should not queue another activation email"
    );
}

#[actix_web::test]
async fn register_activation_resend_hides_email_policy_rejection() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        ));
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
                .key(),
            "1",
        ));
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "policy-pending",
            "email": "policy-pending@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;

    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_LOCAL_EMAIL_ALLOWLIST.key(),
            r#"["allowed.test"]"#,
        ));
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_LOCAL_EMAIL_BLOCKLIST.key(),
            r#"["policy-pending@example.com"]"#,
        ));

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register/resend")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "identifier": "policy-pending@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["message"],
        "If the account can be reactivated, an activation email will be sent"
    );

    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    assert_eq!(
        sender.messages().len(),
        1,
        "policy rejection should not leak by sending another email"
    );
}

#[actix_web::test]
async fn contact_verification_confirm_rejects_invalid_expired_and_replayed_tokens() {
    use sea_orm::{ColumnTrait, QueryFilter};

    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        ));
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://localhost:8080"]"#,
        ));
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/contact-verification/confirm?token=not-a-token")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);
    assert_eq!(
        resp.headers()
            .get("Location")
            .and_then(|value| value.to_str().ok()),
        Some("/app/login?contact_verification=invalid")
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "expiredactive",
            "email": "expired-activation@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let token = common::extract_token_from_mail_message(
        &sender
            .last_message()
            .expect("activation email should be delivered"),
        "token=",
    )
    .expect("activation mail should contain token");

    let token_hash = aster_forge_crypto::sha256_hex(token.as_bytes());
    let record = contact_verification_token::Entity::find()
        .filter(contact_verification_token::Column::TokenHash.eq(token_hash))
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("activation token record should exist");
    let mut active: contact_verification_token::ActiveModel = record.into();
    active.expires_at = Set(Utc::now() - Duration::seconds(1));
    active.update(state.writer_db()).await.unwrap();

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/contact-verification/confirm?token={}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);
    assert_eq!(
        resp.headers()
            .get("Location")
            .and_then(|value| value.to_str().ok()),
        Some("/app/login?contact_verification=expired")
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "replayactive",
            "email": "replay-activation@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;
    let token = common::extract_token_from_mail_message(
        &sender
            .last_message()
            .expect("activation email should be delivered"),
        "token=",
    )
    .expect("activation mail should contain token");

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/contact-verification/confirm?token={}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/contact-verification/confirm?token={}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);
    assert_eq!(
        resp.headers()
            .get("Location")
            .and_then(|value| value.to_str().ok()),
        Some("/app/login?contact_verification=invalid")
    );
}

#[actix_web::test]
async fn contact_verification_tokens_allow_only_one_unconsumed_token_per_purpose() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let user = user_repo::find_by_email(&db, "admin@example.com")
        .await
        .unwrap()
        .expect("admin user should exist");
    let now = Utc::now();

    contact_verification_token_repo::create(
        &db,
        contact_verification_token::ActiveModel {
            user_id: Set(user.id),
            channel: Set(VerificationChannel::Email),
            purpose: Set(VerificationPurpose::RegisterActivation),
            target: Set(user.email.clone()),
            token_hash: Set("token-hash-1".to_string()),
            expires_at: Set(now + Duration::minutes(10)),
            consumed_at: Set(None),
            created_at: Set(now),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let duplicate = contact_verification_token_repo::create(
        &db,
        contact_verification_token::ActiveModel {
            user_id: Set(user.id),
            channel: Set(VerificationChannel::Email),
            purpose: Set(VerificationPurpose::RegisterActivation),
            target: Set(user.email.clone()),
            token_hash: Set("token-hash-2".to_string()),
            expires_at: Set(now + Duration::minutes(20)),
            consumed_at: Set(None),
            created_at: Set(now + Duration::seconds(1)),
            ..Default::default()
        },
    )
    .await;
    assert!(duplicate.is_err());

    let first = contact_verification_token_repo::find_latest_active_for_user(
        &db,
        user.id,
        VerificationChannel::Email,
        VerificationPurpose::RegisterActivation,
    )
    .await
    .unwrap()
    .expect("first token should still be active");
    assert!(
        contact_verification_token_repo::mark_consumed_if_unused(&db, first.id)
            .await
            .unwrap()
    );

    contact_verification_token_repo::create(
        &db,
        contact_verification_token::ActiveModel {
            user_id: Set(user.id),
            channel: Set(VerificationChannel::Email),
            purpose: Set(VerificationPurpose::RegisterActivation),
            target: Set(user.email),
            token_hash: Set("token-hash-3".to_string()),
            expires_at: Set(now + Duration::minutes(30)),
            consumed_at: Set(None),
            created_at: Set(now + Duration::seconds(2)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
}

#[actix_web::test]
async fn admin_invitation_can_be_verified_and_accepted_once() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://localhost:8080"]"#,
        ));
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/admin/users/invitations")
        .insert_header(common::bearer_header(&admin_token))
        .set_json(serde_json::json!({ "email": "invitee@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["email"], "invitee@example.com");
    assert_eq!(body["data"]["status"], "pending");
    assert_eq!(body["data"]["mail_queued"], true);

    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let message = sender
        .last_message()
        .expect("invitation email should be delivered");
    let token = common::extract_token_from_mail_message(&message, "/app/invite/")
        .expect("invitation mail should contain token");

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/auth/invitations/{token}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["email"], "invitee@example.com");

    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/auth/invitations/{token}/accept"))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "invited-user",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    assert!(
        common::extract_cookie(&resp, "aster_access").is_none(),
        "accepting an invitation should not issue auth cookies"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["username"], "invited-user");
    assert_eq!(body["data"]["email"], "invitee@example.com");

    let user = user_repo::find_by_email(state.writer_db(), "invitee@example.com")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.username, "invited-user");
    assert!(user.email_verified_at.is_some());

    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/auth/invitations/{token}/accept"))
        .set_json(serde_json::json!({
            "username": "second-user",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthInvitationAccepted.as_str()
    );
}

#[actix_web::test]
async fn auth_setup_accepts_localhost_http_public_site_url() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/setup")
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

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/setup")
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
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("invalid public_site_url origin")
    );
    assert_eq!(user_repo::count_all(state.writer_db()).await.unwrap(), 0);
}

#[actix_web::test]
async fn auth_login_sets_http_only_session_cookies_without_token_body() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let access = common::extract_cookie(&resp, "aster_access").expect("access cookie missing");
    let refresh = common::extract_cookie(&resp, "aster_refresh").expect("refresh cookie missing");
    let csrf = common::extract_cookie(&resp, "aster_csrf").expect("csrf cookie missing");
    assert!(!access.is_empty());
    assert!(!refresh.is_empty());
    assert!(!csrf.is_empty());
    let access_claims = decode_test_claims(&access, aster_forge_auth::AuthTokenType::Access);
    let refresh_claims = decode_test_claims(&refresh, aster_forge_auth::AuthTokenType::Refresh);
    assert_eq!(access_claims.token_type, TokenType::Access);
    assert!(access_claims.jti.is_none());
    assert_eq!(refresh_claims.token_type, TokenType::Refresh);
    assert!(refresh_claims.jti.is_some());

    let access_cookie = resp
        .response()
        .cookies_0_18()
        .find(|cookie| cookie.name() == "aster_access")
        .expect("access cookie missing");
    assert_eq!(access_cookie.path(), Some("/"));
    assert_eq!(access_cookie.same_site(), Some(SameSite::Lax));
    assert_eq!(access_cookie.http_only(), Some(true));

    let refresh_cookie = resp
        .response()
        .cookies_0_18()
        .find(|cookie| cookie.name() == "aster_refresh")
        .expect("refresh cookie missing");
    assert_eq!(refresh_cookie.path(), Some("/api/v1/auth"));
    assert_eq!(refresh_cookie.same_site(), Some(SameSite::Lax));
    assert_eq!(refresh_cookie.http_only(), Some(true));

    let csrf_cookie = resp
        .response()
        .cookies_0_18()
        .find(|cookie| cookie.name() == "aster_csrf")
        .expect("csrf cookie missing");
    assert_eq!(csrf_cookie.path(), Some("/"));
    assert_eq!(csrf_cookie.same_site(), Some(SameSite::Lax));
    assert_ne!(csrf_cookie.http_only(), Some(true));

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
    assert!(body["data"]["expires_in"].is_number());
    assert!(body["data"]["access_token"].is_null());
    assert!(body["data"]["refresh_token"].is_null());
    assert!(body["data"]["user"].is_null());
}

#[actix_web::test]
async fn auth_cookie_session_can_read_me_refresh_and_logout() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let access = common::extract_cookie(&resp, "aster_access").expect("access cookie missing");
    let refresh = common::extract_cookie(&resp, "aster_refresh").expect("refresh cookie missing");
    let csrf = common::extract_cookie(&resp, "aster_csrf").expect("csrf cookie missing");

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["username"], "admin");
    assert_eq!(body["data"]["role"], "admin");

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rotated_access =
        common::extract_cookie(&resp, "aster_access").expect("rotated access cookie missing");
    let rotated_refresh =
        common::extract_cookie(&resp, "aster_refresh").expect("rotated refresh cookie missing");
    let rotated_csrf =
        common::extract_cookie(&resp, "aster_csrf").expect("rotated csrf cookie missing");
    assert!(!rotated_access.is_empty());
    assert_ne!(rotated_refresh, refresh);
    assert_ne!(rotated_csrf, csrf);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
    assert!(body["data"]["expires_in"].is_number());
    assert!(body["data"]["access_token"].is_null());
    assert!(body["data"]["refresh_token"].is_null());

    let old_refresh_jti = decode_test_claims(&refresh, aster_forge_auth::AuthTokenType::Refresh)
        .jti
        .expect("refresh token should include jti");
    let old_refresh_session =
        auth_session_repo::find_by_refresh_jti(state.reader_db(), &old_refresh_jti)
            .await
            .expect("old refresh session lookup should succeed");
    assert!(old_refresh_session.is_none());
    assert!(
        auth_session_repo::find_by_previous_refresh_jti(state.reader_db(), &old_refresh_jti)
            .await
            .expect("previous refresh session lookup should succeed")
            .is_some()
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/logout")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&rotated_csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &rotated_access,
                &rotated_refresh,
                &rotated_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        common::extract_cookie(&resp, "aster_access").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "aster_refresh").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "aster_csrf").as_deref(),
        Some("")
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["revoked"], true);

    let rotated_refresh_jti =
        decode_test_claims(&rotated_refresh, aster_forge_auth::AuthTokenType::Refresh)
            .jti
            .expect("rotated refresh token should include jti");
    let revoked_refresh_session =
        auth_session_repo::find_by_refresh_jti(state.reader_db(), &rotated_refresh_jti)
            .await
            .expect("revoked refresh session lookup should succeed");
    assert!(
        revoked_refresh_session
            .expect("revoked refresh session should remain queryable")
            .revoked_at
            .is_some()
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&rotated_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&rotated_refresh, &rotated_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
}

#[actix_web::test]
async fn auth_passkey_login_start_rejects_missing_public_site_url_with_config_error() {
    let state = common::setup_with_memory_cache().await;
    let app = create_test_app!(state);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({ "identifier": "admin" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::ConfigPublicSiteUrlRequired.as_str()
    );
    assert_eq!(
        body["msg"],
        "public_site_url must be configured before enabling passkey authentication"
    );
}

/// Starting a passkey sign-in sets no cookie: a request that names no source passes, one from
/// another site is refused.
#[actix_web::test]
async fn auth_passkey_login_start_refuses_only_a_foreign_source() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state);

    for (origin, status) in [(None, 200), (Some("https://evil.example"), 403)] {
        let mut req = test::TestRequest::post()
            .uri("/api/v1/auth/passkeys/login/start")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({ "conditional": true }));
        if let Some(origin) = origin {
            req = req.insert_header(("Origin", origin));
        }
        let resp = test::call_service(&app, req.to_request()).await;
        assert_eq!(resp.status(), status, "{origin:?}");
        if status == 403 {
            let body: Value = test::read_body_json(resp).await;
            assert_eq!(body["code"], AsterErrorCode::Forbidden.as_str());
        }
    }
}

#[actix_web::test]
async fn auth_passkey_login_start_rejects_insecure_public_site_url_with_config_error() {
    let state = common::setup_with_memory_cache().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://example.com"]"#,
        ));
    let app = create_test_app!(state);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({ "identifier": "admin" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::ConfigPublicSiteUrlInvalid.as_str()
    );
    assert_eq!(
        body["msg"],
        "passkey authentication requires HTTPS public_site_url, except localhost"
    );
}

#[actix_web::test]
async fn auth_passkey_register_login_and_replay_protection() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    assert_eq!(passkey["name"], "Laptop");
    assert_eq!(passkey["sign_count"], 0);
    let user_id = admin_user_id(state.writer_db()).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/passkeys")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["limit"], 20);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"]["items"][0]["name"], "Laptop");

    let (flow_id, challenge) = passkey_login_start(&app, Some("admin")).await;
    assert!(challenge.public_key.allow_credentials.is_empty());
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");
    let replay_credential = credential.clone();
    let active_sessions_before_login = auth_session_repo::list_by_user(state.writer_db(), user_id)
        .await
        .expect("session listing should succeed")
        .into_iter()
        .filter(|session| session.revoked_at.is_none())
        .count();

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 200);
    let login_access = common::extract_cookie(&resp, "aster_access").unwrap();
    let login_refresh = common::extract_cookie(&resp, "aster_refresh").unwrap();
    assert!(!login_access.is_empty());
    assert!(!login_refresh.is_empty());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());

    let sessions = auth_session_repo::list_by_user(state.writer_db(), user_id)
        .await
        .expect("session listing should succeed");
    let active_sessions = sessions
        .iter()
        .filter(|session| session.revoked_at.is_none())
        .count();
    assert_eq!(active_sessions, active_sessions_before_login + 1);
    assert!(sessions.iter().any(|session| {
        session.user_agent.as_deref() == Some("AsterYggdrasil Passkey Test/1.0")
    }));

    let resp = passkey_login_finish(&app, &flow_id, replay_credential).await;
    assert_eq!(resp.status(), 401);
}

#[actix_web::test]
async fn auth_passkey_conditional_login_preserves_mediation() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(state.writer_db()).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    let (flow_id, challenge) = conditional_passkey_login_start(&app).await;
    assert!(challenge.public_key.allow_credentials.is_empty());
    assert!(matches!(challenge.mediation, Some(Mediation::Conditional)));

    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 200);
    assert!(common::extract_cookie(&resp, "aster_access").is_some());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
}

#[actix_web::test]
async fn auth_passkey_login_policy_disables_start_and_finish_without_deleting_credentials() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(state.writer_db()).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("registered passkey should remain stored");

    let (flow_id, challenge) = passkey_login_start(&app, Some("admin")).await;
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_PASSKEY_LOGIN_ENABLED.key(),
            "false",
        ));

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "identifier": "admin" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasskeyLoginDisabled.as_str()
    );
    assert_eq!(
        body["msg"],
        "passkey login is disabled by administrator policy"
    );

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 403);
    assert!(common::extract_cookie(&resp, "aster_access").is_none());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasskeyLoginDisabled.as_str()
    );

    let stored_after_disable =
        passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
            .await
            .expect("stored passkey lookup should succeed");
    assert!(
        stored_after_disable.is_some(),
        "disabling passkey login must not delete registered credentials"
    );
}

#[actix_web::test]
async fn auth_sessions_mark_current_and_revoke_selected_session() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (_other_access, other_refresh, other_csrf) = login_session!(app, "admin", "password1234");
    let (current_access, current_refresh, current_csrf) =
        login_session!(app, "admin", "password1234");

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/sessions")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());
    let sessions = body["data"]["items"]
        .as_array()
        .expect("sessions response should be an array");
    assert_eq!(
        sessions
            .iter()
            .filter(|session| session["is_current"].as_bool() == Some(true))
            .count(),
        1
    );

    let other_refresh_jti =
        decode_test_claims(&other_refresh, aster_forge_auth::AuthTokenType::Refresh)
            .jti
            .expect("other refresh token should include jti");
    let other_session =
        auth_session_repo::find_by_refresh_jti(state.reader_db(), &other_refresh_jti)
            .await
            .expect("other session lookup should succeed")
            .expect("other session should exist");
    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/auth/sessions/{}", other_session.id))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&current_csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&other_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&other_refresh, &other_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
}

#[actix_web::test]
async fn auth_sessions_list_clamps_limit_and_uses_cursor() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (_first_access, _first_refresh, _first_csrf) = login_session!(app, "admin", "password1234");
    let (current_access, current_refresh, current_csrf) =
        login_session!(app, "admin", "password1234");
    let _ = login_session!(app, "admin", "password1234");

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/sessions?limit=9999")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert!(body["data"]["total"].as_u64().unwrap() >= 3);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/sessions?limit=1")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let first_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(first_page_items.len(), 1);
    let next_cursor = &body["data"]["next_cursor"];
    let after_last_seen_at = next_cursor["value"]
        .as_str()
        .expect("next cursor should include last_seen_at value");
    let after_id = next_cursor["id"]
        .as_str()
        .expect("next cursor should include session id");

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/sessions?limit=1&after_last_seen_at={}&after_id={}",
            urlencoding::encode(after_last_seen_at),
            urlencoding::encode(after_id),
        ))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let second_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(second_page_items.len(), 1);
    assert_ne!(second_page_items[0]["id"], first_page_items[0]["id"]);
}

#[actix_web::test]
async fn auth_sessions_revoke_others_keeps_current_session() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let (_other_access, other_refresh, other_csrf) = login_session!(app, "admin", "password1234");
    let (current_access, current_refresh, current_csrf) =
        login_session!(app, "admin", "password1234");

    let req = test::TestRequest::delete()
        .uri("/api/v1/auth/sessions/others")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&current_csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["removed"], 2);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&other_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&other_refresh, &other_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&current_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&current_refresh, &current_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn passkeys_list_clamps_limit_and_uses_cursor() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");
    let user_id = admin_user_id(state.writer_db()).await;
    let now = Utc::now();
    for index in 0..3 {
        passkey::ActiveModel {
            user_id: Set(user_id),
            credential_id: Set(format!("credential-{index}")),
            user_handle: Set(uuid::Uuid::new_v4().to_string()),
            credential: Set(StoredPasskeyCredential("{}".to_string())),
            name: Set(format!("Device {index}")),
            transports: Set(None),
            backup_eligible: Set(false),
            backed_up: Set(false),
            sign_count: Set(0),
            created_at: Set(now + Duration::seconds(index)),
            updated_at: Set(now + Duration::seconds(index)),
            last_used_at: Set(None),
            ..Default::default()
        }
        .insert(state.writer_db())
        .await
        .expect("passkey should insert");
    }

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/passkeys?limit=9999")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 3);
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["name"], "Device 2");
    assert_eq!(items[1]["name"], "Device 1");
    assert_eq!(items[2]["name"], "Device 0");

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/passkeys?limit=1")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let first_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(first_page_items.len(), 1);
    assert_eq!(first_page_items[0]["name"], "Device 2");
    let next_cursor = &body["data"]["next_cursor"];
    let after_created_at = next_cursor["value"]
        .as_str()
        .expect("next cursor should include created_at value");
    let after_id = next_cursor["id"]
        .as_i64()
        .expect("next cursor should include passkey id");

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/passkeys?limit=1&after_created_at={}&after_id={after_id}",
            urlencoding::encode(after_created_at),
        ))
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let second_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(second_page_items.len(), 1);
    assert_eq!(second_page_items[0]["name"], "Device 1");
}

#[actix_web::test]
async fn auth_sessions_revoke_current_clears_cookies_and_blocks_refresh() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, refresh, csrf) = login_session!(app, "admin", "password1234");
    let refresh_jti = decode_test_claims(&refresh, aster_forge_auth::AuthTokenType::Refresh)
        .jti
        .expect("refresh token should include jti");
    let session = auth_session_repo::find_by_refresh_jti(state.reader_db(), &refresh_jti)
        .await
        .expect("current session lookup should succeed")
        .expect("current session should exist");

    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/auth/sessions/{}", session.id))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(&access, &refresh, &csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        common::extract_cookie(&resp, "aster_access").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "aster_refresh").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "aster_csrf").as_deref(),
        Some("")
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    // The refused refresh keeps the error's own answer: its JSON body and Content-Type, with the
    // clearing cookies added.
    assert_eq!(
        resp.headers()
            .get(actix_web::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
    assert!(
        resp.headers()
            .get_all(actix_web::http::header::SET_COOKIE)
            .next()
            .is_some(),
        "a refused refresh clears the session cookies"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthTokenInvalid.as_str());
}

#[actix_web::test]
async fn auth_errors_use_stable_public_codes_without_internal_code() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "wrong-password"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCredentialsFailed.as_str());
    // The redundant per-error code was dropped with the Forge envelope move;
    // the top-level code is the stable public contract.
    assert!(body["error"].is_null());
    assert!(body["internal_code"].is_null());
}

#[actix_web::test]
async fn auth_register_requires_username_at_least_four_characters() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .set_json(serde_json::json!({
            "username": "abc",
            "email": "abc@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::BadRequest.as_str());
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("username must be 4-16 characters")
    );
}

#[actix_web::test]
async fn auth_register_enforces_username_policy_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    for (index, (username, expected_message)) in [
        ("abc", "username must be 4-16 characters"),
        ("a2345678901234567", "username must be 4-16 characters"),
        (
            "bad.name",
            "username may only contain letters, numbers, underscores and hyphens",
        ),
        (
            "bad name",
            "username may only contain letters, numbers, underscores and hyphens",
        ),
        (
            "用户名",
            "username may only contain letters, numbers, underscores and hyphens",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let req = test::TestRequest::post()
            .uri("/api/v1/auth/register")
            .set_json(serde_json::json!({
                "username": username,
                "email": format!("invalid-username-{index}@example.com"),
                "password": "password1234"
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "{username} should be rejected");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], AsterErrorCode::BadRequest.as_str());
        assert!(
            body["msg"]
                .as_str()
                .unwrap_or_default()
                .contains(expected_message),
            "unexpected validation message: {}",
            body["msg"]
        );
    }

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .set_json(serde_json::json!({
            "username": "shortpass",
            "email": "shortpass@example.com",
            "password": "1234567"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::BadRequest.as_str());
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("password must be 8-128 characters")
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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
        let req = test::TestRequest::post()
            .uri("/api/v1/auth/register")
            .set_json(serde_json::json!({
                "username": username,
                "email": format!("{username}@example.com"),
                "password": password
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "{username} should be rejected");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], AsterErrorCode::BadRequest.as_str());
        assert!(
            body["msg"]
                .as_str()
                .unwrap_or_default()
                .contains("password must be 8-128 characters")
        );
    }

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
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

    let req = test::TestRequest::post()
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
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("username may only contain letters, numbers, underscores and hyphens")
    );

    let req = test::TestRequest::post()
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
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("password must be 8-128 characters")
    );
}

#[actix_web::test]
async fn forced_password_change_login_restricts_session_until_password_is_changed() {
    let state = common::setup().await;
    let app = create_test_app!(state);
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
    let claims = decode_test_claims(&access, aster_forge_auth::AuthTokenType::Access);
    assert!(claims.password_change);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], true);

    let req = test::TestRequest::get()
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

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .insert_header(common::csrf_header_for(&refresh))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasswordChangeRequired.as_str()
    );

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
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

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], true);

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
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
        common::extract_cookie(&resp, "aster_access").expect("new access cookie missing");
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["status"], "authenticated");

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&new_access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], false);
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

    let req = test::TestRequest::post()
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

    let req = test::TestRequest::post()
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
    let db = state.writer_db().clone();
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

    let user = user_repo::find_by_username(&db, "generated-user")
        .await
        .expect("user lookup should succeed")
        .expect("generated user should exist");
    assert!(user.must_change_password);
    assert!(!user.password_hash.contains(&generated_password));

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
async fn admin_can_toggle_forced_password_change_for_existing_users() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let (status, body) = admin_create_user_with_body!(
        app,
        admin_token,
        &serde_json::json!({
            "username": "toggle-user",
            "email": "toggle-user@example.com",
            "password": "password1234",
            "must_change_password": true
        })
    );
    assert_eq!(status, 201);
    assert!(body["data"].get("generated_password").is_none());
    let user_id = body["data"]["user"]["id"]
        .as_i64()
        .expect("created user should include id");

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/admin/users/{user_id}"))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "must_change_password": false }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], false);

    let (status, body, _access, _refresh, _csrf) =
        login_session_with_body!(app, "toggle-user", "password1234");
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "authenticated");

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/admin/users/{user_id}"))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "must_change_password": true }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["must_change_password"], true);

    let (status, body, _access, _refresh, _csrf) =
        login_session_with_body!(app, "toggle-user", "password1234");
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "password_change_required");

    {
        let state = state.clone();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let update_details: Vec<String> = common::audit_entries(
        &state,
        aster_yggdrasil::services::ops::audit::AuditAction::AdminUpdateUser,
    )
    .await
    .into_iter()
    .filter_map(|entry| entry.details)
    .collect();
    assert!(
        update_details
            .iter()
            .any(|details| details.contains("\"must_change_password\":false"))
    );
    assert!(
        update_details
            .iter()
            .any(|details| details.contains("\"must_change_password\":true"))
    );
}

#[actix_web::test]
async fn auth_change_password_enforces_new_password_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let (mut access, _refresh, _) = login_session!(app, "admin", "password1234");

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "1234567"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .set_json(serde_json::json!({
            "current_password": "password1234",
            "new_password": "12345678"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    access = common::extract_cookie(&resp, "aster_access").expect("new access cookie missing");
    let csrf = common::extract_cookie(&resp, "aster_csrf").expect("new csrf cookie missing");

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .set_json(serde_json::json!({
            "current_password": "12345678",
            "new_password": "a".repeat(129)
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/password")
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
async fn auth_profile_defaults_and_display_name_boundaries() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = test::TestRequest::get()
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

    let req = test::TestRequest::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": "  管理员  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["display_name"], "管理员");

    let max_name = "界".repeat(64);
    let req = test::TestRequest::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": max_name }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["display_name"], "界".repeat(64));

    let too_long_name = "界".repeat(65);
    let req = test::TestRequest::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "display_name": too_long_name }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::BadRequest.as_str());
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("64 characters or fewer")
    );

    let req = test::TestRequest::patch()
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
async fn admin_cannot_change_super_admin_role_or_status() {
    let state = common::setup().await;
    let state_for_lookup = state.clone();
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = test::TestRequest::patch()
        .uri("/api/v1/admin/users/1")
        .insert_header(("Cookie", common::access_cookie_header(&token)))
        .insert_header(common::csrf_header_for(&token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "role": "user" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Forbidden.as_str());

    let req = test::TestRequest::patch()
        .uri("/api/v1/admin/users/1")
        .insert_header(("Cookie", common::access_cookie_header(&token)))
        .insert_header(common::csrf_header_for(&token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "status": "disabled" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Forbidden.as_str());

    let user = user_repo::find_by_id(state_for_lookup.reader_db(), 1)
        .await
        .expect("super admin lookup should succeed");
    assert_eq!(user.role, UserRole::Admin);
    assert_eq!(user.status, UserStatus::Active);
}

#[actix_web::test]
async fn admin_can_update_super_admin_profile_fields() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = test::TestRequest::patch()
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

    let req = test::TestRequest::patch()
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

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/profile/avatar/source")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "source": "gravatar" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["avatar"]["source"], "gravatar");
    assert_eq!(body["data"]["avatar"]["version"], 0);
    assert_eq!(
        body["data"]["avatar"]["url_512"],
        "https://www.gravatar.com/avatar/e64c7d89f26bd1972efa854d13d7dd61?d=identicon&s=512&r=g"
    );
    assert_eq!(
        body["data"]["avatar"]["url_1024"],
        "https://www.gravatar.com/avatar/e64c7d89f26bd1972efa854d13d7dd61?d=identicon&s=1024&r=g"
    );

    let req = test::TestRequest::put()
        .uri("/api/v1/auth/profile/avatar/source")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "source": "upload" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AvatarSourceInvalid.as_str());

    let req = test::TestRequest::put()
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

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/profile/avatar/512")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AvatarNotFound.as_str());

    let req = test::TestRequest::get()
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
    let req = test::TestRequest::post()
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
    let req = test::TestRequest::post()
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

    let req = test::TestRequest::get()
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

    let req = test::TestRequest::get()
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
    let req = test::TestRequest::get()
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

    let req = test::TestRequest::get()
        .uri(&admin_avatar_url)
        .insert_header(common::bearer_header(&token))
        .insert_header((header::IF_NONE_MATCH, admin_avatar_etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);

    let req = test::TestRequest::put()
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

    let req = test::TestRequest::get()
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
    let req = test::TestRequest::post()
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

    let req = test::TestRequest::get()
        .uri(&avatar_url)
        .insert_header(common::bearer_header(&users_operator_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = test::TestRequest::get()
        .uri(&avatar_url)
        .insert_header(common::bearer_header(&texture_operator_token))
        .to_request();
    let error = test::try_call_service(&app, req)
        .await
        .expect_err("operator without users scope should be rejected");
    assert!(error.to_string().contains("admin permission required"));

    let req = test::TestRequest::get()
        .uri(&avatar_url)
        .insert_header(common::bearer_header(&plain_user_token))
        .to_request();
    let error = test::try_call_service(&app, req)
        .await
        .expect_err("plain user should be rejected");
    assert!(error.to_string().contains("admin permission required"));

    let req = test::TestRequest::get()
        .uri("/api/v1/admin/users")
        .insert_header(common::bearer_header(&texture_operator_token))
        .to_request();
    let error = test::try_call_service(&app, req)
        .await
        .expect_err("operator without users scope should not list users");
    assert!(error.to_string().contains("admin permission required"));
}

#[actix_web::test]
async fn cleanup_expired_auth_sessions_removes_only_expired_sessions() {
    let state = common::setup().await;
    let state_for_insert = state.clone();
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let now = Utc::now();

    let expired = auth_session::ActiveModel {
        id: Set("expired-session".to_string()),
        user_id: Set(1),
        current_refresh_jti: Set("expired-refresh-jti".to_string()),
        previous_refresh_jti: Set(None),
        refresh_expires_at: Set(now - Duration::minutes(1)),
        user_agent: Set(None),
        ip_address: Set(None),
        created_at: Set(now - Duration::hours(1)),
        last_seen_at: Set(now - Duration::hours(1)),
        revoked_at: Set(None),
    }
    .insert(state_for_insert.writer_db())
    .await
    .expect("expired auth session should insert");
    let active = auth_session::ActiveModel {
        id: Set("active-session".to_string()),
        user_id: Set(1),
        current_refresh_jti: Set("active-refresh-jti".to_string()),
        previous_refresh_jti: Set(None),
        refresh_expires_at: Set(now + Duration::hours(1)),
        user_agent: Set(None),
        ip_address: Set(None),
        created_at: Set(now),
        last_seen_at: Set(now),
        revoked_at: Set(None),
    }
    .insert(state_for_insert.writer_db())
    .await
    .expect("active auth session should insert");

    let removed =
        aster_yggdrasil::services::auth::local::cleanup_expired_auth_sessions(&state_for_insert)
            .await
            .expect("auth session cleanup should succeed");

    assert_eq!(removed, 1);
    let expired_after = auth_session::Entity::find_by_id(expired.id)
        .one(state_for_insert.reader_db())
        .await
        .expect("expired session query should succeed");
    let active_after = auth_session::Entity::find_by_id(active.id)
        .one(state_for_insert.reader_db())
        .await
        .expect("active session query should succeed");
    assert!(expired_after.is_none());
    assert!(active_after.is_some());
}

#[actix_web::test]
async fn password_reset_request_is_generic_for_unknown_email() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/request")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "email": "missing@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "success");

    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    assert!(sender.messages().is_empty());
}

#[actix_web::test]
async fn password_reset_rotates_session_sends_notice_and_records_audit() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, refresh, csrf) = login_session!(app, "admin", "password1234");

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/request")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "email": "admin@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;

    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let token = extract_password_reset_token(
        &sender
            .last_message()
            .expect("password reset email should be sent"),
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/confirm")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "token": token,
            "new_password": "newsecret456"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;

    let notice = sender
        .last_message()
        .expect("password reset notice should be sent");
    assert_eq!(notice.to.address, "admin@example.com");
    assert_eq!(
        notice.subject,
        format!("Your {DEFAULT_BRANDING_TITLE} Password Was Reset")
    );
    assert!(notice.text_body.contains("Your password was reset"));

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .insert_header(common::csrf_header_for(&access))
        .to_request();
    assert_service_status!(app, req, 401);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .insert_header(common::csrf_header_for(&refresh))
        .to_request();
    assert_service_status!(app, req, 401);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let _ = login_user!(app, "admin", "newsecret456");

    {
        let state = state.clone();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let actions: Vec<String> = aster_yggdrasil::services::ops::audit::recent(
        &state,
        aster_yggdrasil::services::ops::audit::AuditLogFilters::default(),
        200,
    )
    .await
    .unwrap()
    .into_iter()
    .map(|entry| entry.action.as_str().to_string())
    .collect();
    assert!(actions.contains(&"user_request_password_reset".to_string()));
    assert!(actions.contains(&"user_confirm_password_reset".to_string()));
}

#[actix_web::test]
async fn password_reset_rejects_reused_expired_and_wrong_endpoint_tokens() {
    use sea_orm::{ColumnTrait, IntoActiveModel, QueryFilter};

    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/request")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "email": "admin@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let token = extract_password_reset_token(
        &sender
            .last_message()
            .expect("password reset email should be sent"),
    );

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/contact-verification/confirm?token={}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);
    assert_eq!(
        resp.headers()
            .get("Location")
            .and_then(|value| value.to_str().ok()),
        Some("/app/login?contact_verification=invalid")
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/confirm")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "token": token,
            "new_password": "newsecret456"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/confirm")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "token": token,
            "new_password": "anothersecret789"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.contact_verification_invalid");

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/request")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({ "email": "admin@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;
    let expired_token = extract_password_reset_token(
        &sender
            .last_message()
            .expect("password reset email should be sent"),
    );
    let token_hash = aster_forge_crypto::sha256_hex(expired_token.as_bytes());
    let record = contact_verification_token::Entity::find()
        .filter(contact_verification_token::Column::TokenHash.eq(token_hash))
        .one(&db)
        .await
        .unwrap()
        .expect("password reset token record should exist");
    let mut active = record.into_active_model();
    active.expires_at = Set(Utc::now() - Duration::seconds(1));
    active.update(&db).await.unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/password/reset/confirm")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "token": expired_token,
            "new_password": "newsecret456"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 410);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.contact_verification_expired");
}

#[actix_web::test]
async fn email_change_confirms_resends_and_sends_notice() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/email/change")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .set_json(serde_json::json!({ "new_email": "new-admin@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["pending_email"], "new-admin@example.com");
    common::flush_mail_outbox(&state).await;

    let user = user_repo::find_by_email(&db, "admin@example.com")
        .await
        .unwrap()
        .expect("admin user should still use old email");
    assert_eq!(user.pending_email.as_deref(), Some("new-admin@example.com"));

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/email/change/resend")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;

    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let token = common::extract_token_from_mail_message(
        &sender
            .last_message()
            .expect("contact change confirmation email should be sent"),
        "token=",
    )
    .expect("contact change email should include token");

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/contact-verification/confirm?token={}",
            urlencoding::encode(&token)
        ))
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 302);
    let location = resp
        .headers()
        .get("Location")
        .and_then(|value| value.to_str().ok())
        .expect("contact verification redirect location missing");
    assert_eq!(
        location,
        "/app/settings/security?contact_verification=email-changed&email=new-admin%40example.com"
    );
    common::flush_mail_outbox(&state).await;

    let updated = user_repo::find_by_email(&db, "new-admin@example.com")
        .await
        .unwrap()
        .expect("admin email should be changed");
    assert_eq!(updated.pending_email, None);
    let notice = sender
        .last_message()
        .expect("contact change notice should be sent");
    assert_eq!(notice.to.address, "admin@example.com");
    assert!(notice.text_body.contains("new-admin@example.com"));
}

#[actix_web::test]
async fn email_change_rejects_conflicts_and_pending_activation() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (admin_access, _refresh, admin_csrf) = login_session!(app, "admin", "password1234");
    let admin_token = login_user!(app, "admin", "password1234");
    let _user_id = admin_create_user!(
        app,
        admin_token,
        "otheruser",
        "other@example.com",
        "password1234"
    );

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/email/change")
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(&admin_access, &admin_csrf),
        ))
        .insert_header(common::csrf_header(&admin_csrf))
        .set_json(serde_json::json!({ "new_email": "other@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.email_exists");

    let mut admin = user_repo::find_by_email(state.writer_db(), "admin@example.com")
        .await
        .unwrap()
        .expect("admin user should exist")
        .into_active_model();
    admin.email_verified_at = Set(None);
    admin.update(state.writer_db()).await.unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/email/change")
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(&admin_access, &admin_csrf),
        ))
        .insert_header(common::csrf_header(&admin_csrf))
        .set_json(serde_json::json!({ "new_email": "pending-new@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.pending_activation");
}

#[actix_web::test]
async fn email_change_resend_applies_the_same_allowlist_as_confirmation() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
                .key(),
            "0",
        ));
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/email/change")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .set_json(serde_json::json!({ "new_email": "new-admin@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");
    let sent_before = sender.messages().len();

    // The pending domain falls out of the allowlist without being
    // blocklisted: confirmation would reject it, so resend must too.
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_LOCAL_EMAIL_ALLOWLIST.key(),
            r#"["allowed.test"]"#,
        ));

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/email/change/resend")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .insert_header(common::csrf_header(&csrf))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.email_not_allowlisted");

    common::flush_mail_outbox(&state).await;
    assert_eq!(
        sender.messages().len(),
        sent_before,
        "resend must not mail a link the confirmation step would reject"
    );
}

#[actix_web::test]
async fn concurrent_contact_verification_requests_send_one_email_per_cooldown() {
    let state = common::setup().await;
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
                .key(),
            "3600",
        ));
    state
        .runtime_config
        .values()
        .apply(common::system_config_model(
            aster_yggdrasil::config::auth_runtime::AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS.key(),
            "3600",
        ));
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let admin_id = admin_user_id(state.writer_db()).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("test state should use memory mail sender");

    // Password reset: both requests race the cooldown; only the one that
    // wins the user-row lock may issue a token.
    common::flush_mail_outbox(&state).await;
    let sent_before = sender.messages().len();
    let (first, second) = tokio::join!(
        aster_yggdrasil::services::auth::local::request_password_reset(&state, "admin@example.com"),
        aster_yggdrasil::services::auth::local::request_password_reset(&state, "admin@example.com"),
    );
    assert!(first.unwrap().user.is_some());
    assert!(second.unwrap().user.is_some());
    common::flush_mail_outbox(&state).await;
    assert_eq!(
        sender.messages().len() - sent_before,
        1,
        "concurrent password reset requests must send exactly one email"
    );

    // Email change resend: same race on the contact-change cooldown. The
    // pending address is seeded directly so no token exists yet.
    let mut admin = user_repo::find_by_id(state.writer_db(), admin_id)
        .await
        .unwrap()
        .into_active_model();
    admin.pending_email = Set(Some("pending-admin@example.com".to_string()));
    admin.update(state.writer_db()).await.unwrap();
    let sent_before = sender.messages().len();
    let (first, second) = tokio::join!(
        aster_yggdrasil::services::auth::local::resend_email_change(&state, admin_id),
        aster_yggdrasil::services::auth::local::resend_email_change(&state, admin_id),
    );
    let sent = [first.unwrap(), second.unwrap()]
        .into_iter()
        .filter(Option::is_some)
        .count();
    assert_eq!(
        sent, 1,
        "exactly one concurrent resend may pass the cooldown"
    );
    common::flush_mail_outbox(&state).await;
    assert_eq!(
        sender.messages().len() - sent_before,
        1,
        "concurrent email change resends must send exactly one email"
    );
}

#[actix_web::test]
async fn email_change_request_rejects_current_email() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let admin_id = admin_user_id(state.writer_db()).await;

    let error = aster_yggdrasil::services::auth::local::request_email_change(
        &state,
        admin_id,
        "  Admin@Example.com ",
    )
    .await
    .expect_err("requesting the current email must be rejected");
    assert_eq!(
        error.message(),
        "new email must be different from current email"
    );
    let admin = user_repo::find_by_id(state.writer_db(), admin_id)
        .await
        .unwrap();
    assert_eq!(admin.pending_email, None);
}

#[actix_web::test]
async fn admin_create_user_rejects_unregistered_or_non_admin_area_scopes() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    for payload in [
        serde_json::json!({
            "username": "unreg-scope",
            "email": "unreg-scope@example.com",
            "password": "password123",
            "role": "operator",
            "operator_scopes": ["com.example.plugin.permission.admin.dashboard"]
        }),
        serde_json::json!({
            "username": "cap-scope",
            "email": "cap-scope@example.com",
            "password": "password123",
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.capability.texture.upload"]
        }),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/admin/users")
            .insert_header(common::bearer_header(&admin_token))
            .set_json(payload)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(
            body["code"], "permission.not_registered",
            "unexpected error body: {body}"
        );
    }
}

#[actix_web::test]
async fn permissions_dictionary_is_readable_by_any_authenticated_account() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);
    admin_create_user!(
        app,
        admin_token,
        "perm-reader",
        "perm-reader@example.com",
        "password1234"
    );
    let (reader_token, _, _) = login_session!(app, "perm-reader", "password1234");

    let req = test::TestRequest::get()
        .uri("/api/v1/permissions")
        .insert_header(common::bearer_header(&reader_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let permissions = body["data"]["permissions"]
        .as_array()
        .expect("permissions array");
    assert_eq!(permissions.len(), 13, "built-in registry size");
    let ids: Vec<&str> = permissions
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(
        ids.contains(&"com.astercosm.yggdrasil.capability.texture.upload"),
        "capability descriptors must be present for player-facing labels: {ids:?}"
    );

    let req = test::TestRequest::get()
        .uri("/api/v1/permissions")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "anonymous access must be rejected");
}

/// Fetches the permission label bundle; returns status, headers and the
/// parsed body (`None` only when the response body is empty).
async fn get_permission_localizations<S, B, E>(
    app: &S,
    token: &str,
    locale: Option<&str>,
    if_none_match: Option<header::HeaderValue>,
) -> (
    actix_web::http::StatusCode,
    header::HeaderMap,
    Option<Value>,
)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let uri = match locale {
        Some(locale) => format!("/api/v1/permissions/localizations?locale={locale}"),
        None => "/api/v1/permissions/localizations".to_string(),
    };
    let mut req = test::TestRequest::get()
        .uri(&uri)
        .insert_header(common::bearer_header(token));
    if let Some(value) = if_none_match {
        req = req.insert_header((header::IF_NONE_MATCH, value));
    }
    let resp = test::call_service(app, req.to_request()).await;
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = test::read_body(resp).await;
    let body = (!bytes.is_empty()).then(|| serde_json::from_slice(&bytes).expect("json body"));
    (status, headers, body)
}

fn header_str(headers: &header::HeaderMap, name: header::HeaderName) -> &str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

#[actix_web::test]
async fn permission_localizations_resolve_locales_and_cover_every_descriptor() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);
    admin_create_user!(
        app,
        admin_token,
        "perm-l10n",
        "perm-l10n@example.com",
        "password1234"
    );
    let (token, _, _) = login_session!(app, "perm-l10n", "password1234");

    let req = test::TestRequest::get()
        .uri("/api/v1/permissions")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let body: Value = test::read_body_json(test::call_service(&app, req).await).await;
    let descriptors = body["data"]["permissions"]
        .as_array()
        .expect("permissions array")
        .clone();

    let (status, headers, zh) =
        get_permission_localizations(&app, &token, Some("zh-CN"), None).await;
    assert_eq!(status, 200);
    let zh = zh.expect("zh body");
    assert_eq!(
        header_str(&headers, header::CACHE_CONTROL),
        "private, no-cache"
    );
    let etag = header_str(&headers, header::ETAG);
    assert!(
        etag.starts_with("\"sha256-") && etag.ends_with('"'),
        "strong ETag expected, got {etag:?}"
    );
    assert_eq!(zh["data"]["requested_locale"], "zh-CN");
    assert_eq!(zh["data"]["resolved_locale"], "zh");
    assert_eq!(
        zh["data"]["messages"]["admin.users.bans.scope.texture_upload"],
        "材质上传与衣柜管理"
    );

    let (status, _, fr) = get_permission_localizations(&app, &token, Some("fr-FR"), None).await;
    let fr = fr.expect("fr body");
    assert_eq!(status, 200);
    assert_eq!(fr["data"]["requested_locale"], "fr-FR");
    assert_eq!(fr["data"]["resolved_locale"], "en");

    let (status, _, default) = get_permission_localizations(&app, &token, None, None).await;
    let default = default.expect("default body");
    assert_eq!(status, 200);
    assert_eq!(default["data"]["requested_locale"], "en");
    assert_eq!(default["data"]["resolved_locale"], "en");
    assert_eq!(default["data"]["revision"], zh["data"]["revision"]);
    assert_eq!(default["data"]["messages"], fr["data"]["messages"]);

    // Every descriptor key is translated in both locales, and the
    // descriptor's English `label` comes from the same table.
    for descriptor in &descriptors {
        let key = descriptor["label_i18n_key"].as_str().expect("label key");
        let zh_text = zh["data"]["messages"][key].as_str();
        assert!(
            zh_text.is_some_and(|text| !text.is_empty()),
            "zh lacks {key}"
        );
        assert_eq!(
            default["data"]["messages"][key], descriptor["label"],
            "descriptor label must match the default-locale translation of {key}"
        );
    }
    assert_eq!(
        zh["data"]["messages"].as_object().map(serde_json::Map::len),
        Some(descriptors.len())
    );
}

#[actix_web::test]
async fn permission_localizations_negotiate_strong_etag() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    let (_, headers, _) =
        get_permission_localizations(&app, &admin_token, Some("zh-CN"), None).await;
    let etag = header_str(&headers, header::ETAG).to_string();
    let header_value = |raw: &str| header::HeaderValue::from_str(raw).expect("header value");

    // Match: exact strong tag, weak form (If-None-Match uses weak
    // comparison), inside a list, and the wildcard.
    for candidate in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"stale\", {etag}"),
        "*".to_string(),
    ] {
        let (status, headers, body) = get_permission_localizations(
            &app,
            &admin_token,
            Some("zh-CN"),
            Some(header_value(&candidate)),
        )
        .await;
        assert_eq!(status, 304, "If-None-Match {candidate:?} must revalidate");
        assert_eq!(header_str(&headers, header::ETAG), etag);
        assert_eq!(
            header_str(&headers, header::CACHE_CONTROL),
            "private, no-cache"
        );
        assert!(body.is_none(), "304 must not carry a body: {body:?}");
    }

    // Mismatch or malformed: full 200 with body.
    let unquoted = etag.trim_matches('"').to_string();
    for candidate in [
        header_value("\"stale\""),
        header_value(&unquoted),
        header_value("W/"),
        header::HeaderValue::from_bytes(&[0xff, 0xfe]).expect("opaque header bytes"),
    ] {
        let (status, headers, body) = get_permission_localizations(
            &app,
            &admin_token,
            Some("zh-CN"),
            Some(candidate.clone()),
        )
        .await;
        assert_eq!(status, 200, "If-None-Match {candidate:?} must not match");
        assert_eq!(header_str(&headers, header::ETAG), etag);
        let body = body.expect("200 must carry the bundle");
        assert_eq!(body["data"]["resolved_locale"], "zh");
    }

    // The tag is per requested locale: another locale's tag never matches,
    // even when both resolve to the same messages.
    for locale in ["zh", "en", "fr-FR"] {
        let (status, headers, _) = get_permission_localizations(
            &app,
            &admin_token,
            Some(locale),
            Some(header_value(&etag)),
        )
        .await;
        assert_eq!(status, 200, "{locale} must not reuse the zh-CN tag");
        assert_ne!(header_str(&headers, header::ETAG), etag);
    }
}

#[actix_web::test]
async fn permission_localizations_reject_malformed_locale_and_anonymous_access() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let admin_token = setup_admin!(app);

    for locale in ["zh_CN", "x", "zh--CN", "%20", "en-u", "zh-x", "en-a"] {
        let (status, headers, body) =
            get_permission_localizations(&app, &admin_token, Some(locale), None).await;
        assert_eq!(status, 400, "locale {locale:?} must be rejected");
        let body = body.expect("400 must carry an error envelope");
        assert_eq!(body["code"], "request.malformed", "unexpected body: {body}");
        assert!(headers.get(header::ETAG).is_none());
    }

    let req = test::TestRequest::get()
        .uri("/api/v1/permissions/localizations?locale=zh-CN")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "anonymous access must be rejected");
}

#[actix_web::test]
async fn change_password_returns_post_change_account_state() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let admin_id = admin_user_id(state.writer_db()).await;
    let mut admin = user_repo::find_by_id(state.writer_db(), admin_id)
        .await
        .unwrap()
        .into_active_model();
    admin.must_change_password = Set(true);
    admin.update(state.writer_db()).await.unwrap();

    let info = aster_yggdrasil::services::auth::local::change_password(
        &state,
        admin_id,
        "password1234",
        "newpassword1234",
    )
    .await
    .unwrap();
    assert!(
        !info.must_change_password,
        "response must reflect the cleared forced-change flag"
    );
}

#[actix_web::test]
async fn concurrent_password_changes_abort_the_stale_one() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let admin_id = admin_user_id(state.writer_db()).await;
    let before = user_repo::find_by_id(state.writer_db(), admin_id)
        .await
        .unwrap();

    // The scheduler decides whether the loser verifies before or after the
    // winner commits. Before: it must notice at commit that the verified
    // credentials changed (`auth.token_invalid`). After: the old password no
    // longer verifies (`auth.credentials_failed`). Either way it must never
    // overwrite the winner. The commit-time abort itself is covered
    // deterministically by the password_change unit test.
    let (first, second) = tokio::join!(
        aster_yggdrasil::services::auth::local::change_password(
            &state,
            admin_id,
            "password1234",
            "first-new-password",
        ),
        aster_yggdrasil::services::auth::local::change_password(
            &state,
            admin_id,
            "password1234",
            "second-new-password",
        ),
    );
    let (winner_password, loser) = match (first, second) {
        (Ok(_), Err(error)) => ("first-new-password", error),
        (Err(error), Ok(_)) => ("second-new-password", error),
        other => panic!("exactly one concurrent change must succeed: {other:?}"),
    };
    assert!(
        matches!(
            loser.api_error_code(),
            AsterErrorCode::AuthTokenInvalid | AsterErrorCode::AuthCredentialsFailed
        ),
        "unexpected loser error: {loser:?}"
    );

    let after = user_repo::find_by_id(state.writer_db(), admin_id)
        .await
        .unwrap();
    assert!(
        aster_yggdrasil::services::auth::local::verify_user_password(
            &state,
            winner_password,
            &after.password_hash,
        )
        .await
        .unwrap(),
        "the stored hash must belong to the winning change"
    );
    assert!(after.session_version > before.session_version);
}

/// Two application instances contending for the database the way a
/// deployment does: separate instances (pools) on PostgreSQL and MySQL; one
/// instance on SQLite, whose deployments serialize every write transaction
/// through a single writer connection (a second SQLite process on the same
/// file fails with `database is locked` before any constraint is checked).
async fn contending_instances() -> (
    aster_yggdrasil::runtime::AppState,
    aster_yggdrasil::runtime::AppState,
    aster_forge_utils::raii::TempDirGuard,
) {
    let (state, peer, guard) = common::setup_instance_pair().await;
    if state.writer_db().get_database_backend() == sea_orm::DbBackend::Sqlite {
        return (state.clone(), state, guard);
    }
    (state, peer, guard)
}

/// Polls the server's lock-wait view until a session of this test's database
/// waits on a row lock; fails after 10 s. A condition, not a fixed delay.
async fn wait_for_lock_waiter(state: &aster_yggdrasil::runtime::AppState) {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};

    // Both instance pools hold their single connection (the request and the
    // rival), so observe through a separate one.
    let db = aster_yggdrasil::db::connect_with_metrics(
        &state.config.database,
        aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .unwrap();
    let backend = db.get_database_backend();
    let sql = match backend {
        DbBackend::Postgres => {
            "SELECT COUNT(*)::bigint FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'"
        }
        DbBackend::MySql => {
            "SELECT COUNT(*) FROM performance_schema.data_lock_waits w \
             JOIN performance_schema.data_locks l \
               ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID \
             WHERE l.OBJECT_SCHEMA = DATABASE()"
        }
        backend => panic!("no lock-wait view for {backend:?}"),
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let waiting: i64 = db
            .query_one_raw(Statement::from_string(backend, sql))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        if waiting > 0 {
            db.close().await.unwrap();
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the claim never blocked on the rival's lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

/// Two accounts race to claim the same new address. The rival's claim is held
/// in an open transaction while the request runs, so the request's
/// availability check sees nothing and its own write lands on the
/// `idx_users_pending_email` unique index once the rival commits. The loser
/// must get the ordinary `auth.email_exists` validation response, never a raw
/// database error or a distinguishable message.
///
/// Needs row-level write concurrency (PostgreSQL, MySQL). SQLite serializes
/// the request behind the rival's transaction, so its availability check
/// already sees the committed claim; that path is covered by
/// `concurrent_email_change_requests_for_one_address_admit_exactly_one`, and
/// the unique-violation mapping itself by the service's unit tests on SQLite.
#[actix_web::test]
async fn pending_email_claim_losing_a_race_maps_to_email_exists() {
    use sea_orm::{ColumnTrait, QueryFilter};

    let (state, peer, _guard) = common::setup_instance_pair().await;
    if state.writer_db().get_database_backend() == sea_orm::DbBackend::Sqlite {
        return;
    }
    let winner = user_repo::create(
        state.writer_db(),
        "racewinner",
        "race-winner@example.com",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    let loser = user_repo::create(
        state.writer_db(),
        "raceloser",
        "race-loser@example.com",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    const CONTESTED: &str = "contested@example.com";

    let rival = aster_forge_db::transaction::begin_write(peer.writer_db())
        .await
        .unwrap();
    aster_yggdrasil::entities::user::Entity::update_many()
        .col_expr(
            aster_yggdrasil::entities::user::Column::PendingEmail,
            sea_orm::sea_query::Expr::value(Some(CONTESTED.to_string())),
        )
        .filter(aster_yggdrasil::entities::user::Column::Id.eq(winner.id))
        .exec(&rival)
        .await
        .unwrap();

    let request = {
        let state = state.clone();
        let loser_id = loser.id;
        tokio::spawn(async move {
            aster_yggdrasil::services::auth::local::request_email_change(
                &state, loser_id, CONTESTED,
            )
            .await
        })
    };
    // Sync point: commit only once the database reports the request waiting
    // on a lock. The only lock it can wait for is the rival's uncommitted
    // `idx_users_pending_email` entry, taken by the claim's UPDATE, so the
    // request has provably passed its availability check (which saw no
    // claim) and the unique violation must surface through the mapping.
    wait_for_lock_waiter(&peer).await;
    aster_forge_db::transaction::commit(rival).await.unwrap();

    let error = request
        .await
        .unwrap()
        .expect_err("the second claim of a pending email must be rejected");
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::AuthEmailExists,
        "backend {:?}: {error:?}",
        state.writer_db().get_database_backend()
    );
    assert_eq!(error.status_code(), 400);
    assert_eq!(error.message(), "email already exists");

    let loser = user_repo::find_by_id(state.writer_db(), loser.id)
        .await
        .unwrap();
    assert_eq!(loser.pending_email, None, "the losing claim must roll back");
    let winner = user_repo::find_by_id(state.writer_db(), winner.id)
        .await
        .unwrap();
    assert_eq!(winner.pending_email.as_deref(), Some(CONTESTED));
    let loser_tokens = contact_verification_token::Entity::find()
        .filter(contact_verification_token::Column::UserId.eq(loser.id))
        .all(state.writer_db())
        .await
        .unwrap();
    assert!(
        loser_tokens.is_empty(),
        "no verification token may be issued for the losing claim"
    );
}

/// Two accounts submit the same new address at the same time: exactly one
/// claim wins, the other gets the same `auth.email_exists` response the
/// availability check gives.
#[actix_web::test]
async fn concurrent_email_change_requests_for_one_address_admit_exactly_one() {
    let (state, peer, _guard) = contending_instances().await;
    let first = user_repo::create(
        state.writer_db(),
        "concurrent1",
        "concurrent-1@example.com",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();
    let second = user_repo::create(
        state.writer_db(),
        "concurrent2",
        "concurrent-2@example.com",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();

    let (left, right) = tokio::join!(
        aster_yggdrasil::services::auth::local::request_email_change(
            &state,
            first.id,
            "shared-target@example.com"
        ),
        aster_yggdrasil::services::auth::local::request_email_change(
            &peer,
            second.id,
            "shared-target@example.com"
        ),
    );
    let outcomes = [left, right];
    assert_eq!(
        outcomes.iter().filter(|outcome| outcome.is_ok()).count(),
        1,
        "exactly one claim may win: {outcomes:?}"
    );
    let error = outcomes
        .into_iter()
        .find_map(Result::err)
        .expect("one claim must lose");
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthEmailExists);
    assert_eq!(error.message(), "email already exists");
}
