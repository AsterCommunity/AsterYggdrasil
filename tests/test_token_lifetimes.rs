//! Token lifetimes are runtime settings that apply without a restart: a token pair issued after
//! `auth_access_token_ttl_secs` or `auth_refresh_token_ttl_secs` changed is signed with the new
//! values, and its `expires_in`, cookie lifetimes and session `refresh_expires_at` agree with it.

#[macro_use]
mod common;

use actix_web::test;
use aster_yggdrasil::config::definitions::{
    AUTH_ACCESS_TOKEN_TTL_SECS_KEY, AUTH_REFRESH_TOKEN_TTL_SECS_KEY,
};
use aster_yggdrasil::db::repository::auth_session_repo;
use aster_yggdrasil::runtime::AppState;
use base64::Engine as _;
use serde_json::Value;

const ACCESS_TTL_SECS: i64 = 120;
const REFRESH_TTL_SECS: i64 = 3_600;

/// Changes a runtime setting the way the admin API does: the stored row, then the running
/// snapshot.
async fn set_runtime_setting(state: &AppState, key: &str, value: &str) {
    let saved = state
        .forge_stores
        .system_config
        .upsert(aster_forge_config::SystemConfigUpsert {
            key,
            value,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .expect("the setting should save");
    state.runtime_config().apply(saved);
}

/// The `iat`, `exp` and `jti` claims of a signed token, read from its payload.
fn timing_claims(token: &str) -> (i64, i64, Option<String>) {
    let payload = token.split('.').nth(1).expect("a JWT has a payload");
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .expect("the payload is base64url");
    let claims: Value = serde_json::from_slice(&payload).expect("the payload is JSON");
    (
        claims["iat"].as_i64().expect("iat"),
        claims["exp"].as_i64().expect("exp"),
        claims["jti"].as_str().map(str::to_owned),
    )
}

/// The `Max-Age` of the cookie `name` the response sets.
fn cookie_max_age<B>(resp: &actix_web::dev::ServiceResponse<B>, name: &str) -> i64 {
    resp.headers()
        .get_all(actix_web::http::header::SET_COOKIE)
        .filter_map(|value| value.to_str().ok())
        .filter(|raw| raw.starts_with(&format!("{name}=")))
        .find_map(|raw| {
            raw.split(';')
                .find_map(|attribute| attribute.trim().strip_prefix("Max-Age="))
                .map(|age| age.parse().expect("Max-Age is a number"))
        })
        .unwrap_or_else(|| panic!("{name} cookie with a Max-Age"))
}

/// Asserts that a login or refresh response issued its pair with the changed lifetimes, and
/// returns the refresh and CSRF cookies for the next refresh.
async fn assert_new_lifetimes<B: actix_web::body::MessageBody>(
    state: &AppState,
    resp: actix_web::dev::ServiceResponse<B>,
) -> (String, String) {
    assert_eq!(resp.status(), 200);
    let access = common::extract_cookie(&resp, "aster_access").expect("access cookie");
    let refresh = common::extract_cookie(&resp, "aster_refresh").expect("refresh cookie");
    let csrf = common::extract_cookie(&resp, "aster_csrf").expect("csrf cookie");
    assert_eq!(cookie_max_age(&resp, "aster_access"), ACCESS_TTL_SECS);
    assert_eq!(cookie_max_age(&resp, "aster_refresh"), REFRESH_TTL_SECS);
    assert_eq!(cookie_max_age(&resp, "aster_csrf"), REFRESH_TTL_SECS);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["expires_in"], ACCESS_TTL_SECS);

    let (access_iat, access_exp, _) = timing_claims(&access);
    assert_eq!(access_exp - access_iat, ACCESS_TTL_SECS);
    let (refresh_iat, refresh_exp, jti) = timing_claims(&refresh);
    assert_eq!(refresh_exp - refresh_iat, REFRESH_TTL_SECS);
    let session = auth_session_repo::find_by_refresh_jti(
        state.writer_db(),
        &jti.expect("a refresh token has a jti"),
    )
    .await
    .unwrap()
    .expect("the session row tracks the refresh token");
    assert_eq!(session.refresh_expires_at.timestamp(), refresh_exp);
    (refresh, csrf)
}

#[actix_web::test]
async fn changed_lifetimes_reach_the_next_login_and_refresh_without_a_restart() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    // The running state issued a pair with the defaults first.
    let _ = setup_admin!(app);

    set_runtime_setting(
        &state,
        AUTH_ACCESS_TOKEN_TTL_SECS_KEY,
        &ACCESS_TTL_SECS.to_string(),
    )
    .await;
    set_runtime_setting(
        &state,
        AUTH_REFRESH_TOKEN_TTL_SECS_KEY,
        &REFRESH_TTL_SECS.to_string(),
    )
    .await;

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let (refresh, csrf) = assert_new_lifetimes(&state, test::call_service(&app, req).await).await;

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .to_request();
    assert_new_lifetimes(&state, test::call_service(&app, req).await).await;
}
