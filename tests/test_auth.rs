//! Integration tests for local auth routes.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::{body::MessageBody, cookie_0_18::SameSite, http::header, test};
use aster_forge_auth::SessionId;
use aster_forge_auth::tokens::Restriction;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::passkey_repo;
use aster_yggdrasil::entities::passkey;
use aster_yggdrasil::runtime::{AccountRuntimeState as _, AppState};
use aster_yggdrasil::types::passkey::StoredPasskeyCredential;
use base64::Engine as _;
use chrono::Duration;
use sea_orm::{ActiveModelTrait, Set};
use serde_json::Value;
use std::io::Cursor;
use webauthn_authenticator_rs::prelude::{Url, WebauthnAuthenticator};
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};
use webauthn_rs_proto::{AllowCredentials, Mediation, ResidentKeyRequirement};

const TEST_BROWSER_ORIGIN: &str = "http://localhost:8080";

/// The session and restriction of a browser access token, while its session is live: the check
/// every authenticated request runs.
async fn live_session(state: &AppState, access: &str) -> Option<(SessionId, Restriction)> {
    state
        .accounts()
        .sessions()
        .live(access)
        .await
        .expect("the session lookup should run")
        .map(|live| (live.session().clone(), live.restriction()))
}

macro_rules! login_session {
    ($app:expr, $identifier:expr, $password:expr) => {{
        let req = crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "identifier": $identifier,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "login should return 200");
        let access = common::extract_cookie(&resp, "ygg-access").expect("access cookie missing");
        let refresh =
            common::extract_cookie(&resp, "ygg-refresh").expect("refresh cookie missing");
        let csrf = common::extract_cookie(&resp, "ygg-csrf").expect("csrf cookie missing");
        (access, refresh, csrf)
    }};
}

macro_rules! login_session_with_body {
    ($app:expr, $identifier:expr, $password:expr) => {{
        let req = crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "identifier": $identifier,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        let status = resp.status();
        let access = common::extract_cookie(&resp, "ygg-access");
        let refresh = common::extract_cookie(&resp, "ygg-refresh");
        let csrf = common::extract_cookie(&resp, "ygg-csrf");
        let body: Value = test::read_body_json(resp).await;
        (status, body, access, refresh, csrf)
    }};
}

macro_rules! admin_create_user_with_body {
    ($app:expr, $admin_token:expr, $payload:expr) => {{
        let req = crate::common::request::post()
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
    let req = crate::common::request::post()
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
    let req = crate::common::request::get()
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
    format!("ygg-access={access_token}; ygg-csrf={csrf_token}")
}

fn configure_passkey_public_site_url(state: &aster_yggdrasil::runtime::AppState) {
    crate::common::apply_setting(
        state,
        aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
        r#"["http://localhost:8080"]"#,
    );
}

async fn admin_user_id(state: &AppState) -> i64 {
    common::accounts::account_by_identifier(state, "admin")
        .await
        .expect("admin user should exist")
        .id()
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

/// The live panel sessions the account of `access_token` sees in its device list.
async fn listed_sessions<S, B, E>(app: &S, access_token: &str) -> Vec<Value>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::get()
        .uri("/api/v1/auth/sessions")
        .insert_header(("Cookie", common::access_cookie_header(access_token)))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200, "the session list should load");
    let body: Value = test::read_body_json(resp).await;
    body["data"]["items"]
        .as_array()
        .expect("the session list is an array")
        .clone()
}

async fn start_passkey_registration<S, B, E>(
    app: &S,
    access_token: &str,
    csrf_token: &str,
    name: &str,
) -> (String, CreationChallengeResponse)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/register/start")
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(access_token, csrf_token),
        ))
        .insert_header(common::csrf_header(csrf_token))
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
    (flow_id, challenge)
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
    let (flow_id, challenge) =
        start_passkey_registration(app, access_token, csrf_token, name).await;
    let mut softpasskey = SoftPasskey::new(true);
    let credential = softpasskey
        .do_registration(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey registration should succeed");
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/register/finish")
        .insert_header(("Host", "localhost:8080"))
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

async fn passkey_login_start<S, B, E>(app: &S) -> (String, RequestChallengeResponse)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    passkey_login_start_with_body(app, serde_json::json!({})).await
}

async fn passkey_login_start_with_body<S, B, E>(
    app: &S,
    payload: Value,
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
    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Host", "localhost:8080"))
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
    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Host", "localhost:8080"))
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
    let req = crate::common::request::post()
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

#[path = "test_auth/setup.rs"]
mod setup;

#[path = "test_auth/session.rs"]
mod session;

#[path = "test_auth/passkeys.rs"]
mod passkeys;

#[path = "test_auth/password.rs"]
mod password;

#[path = "test_auth/profile.rs"]
mod profile;

#[path = "test_auth/permission.rs"]
mod permission;
