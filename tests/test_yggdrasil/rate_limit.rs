#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{common, configure_yggdrasil_public_site_url, setup_yggdrasil};
use actix_web::test;
use aster_yggdrasil::config::RateLimitConfig;
use serde_json::Value;
use std::{num::NonZeroU32, num::NonZeroU64};

/// Yggdrasil with an `auth` tier of one attempt a minute: Forge's credential verifier takes every
/// password attempt (`authenticate`, `signout`) from that identifier's bucket (AsterForge #743).
/// The attempts below come from distinct peers, so the per-IP tier on the same setting never
/// answers for them.
async fn setup_yggdrasil_with_strict_auth_rate_limit() -> aster_yggdrasil::runtime::AppState {
    let state = common::setup_with_config(|config| {
        config.rate_limit = RateLimitConfig {
            enabled: true,
            auth: aster_forge_cache::GcraLimitConfig::new(
                NonZeroU64::new(60).unwrap(),
                NonZeroU32::new(1).unwrap(),
            )
            .unwrap(),
            ..Default::default()
        };
    })
    .await;
    aster_yggdrasil::services::texture::clear_texture_byte_caches_for_tests();
    configure_yggdrasil_public_site_url(&state).await;
    state
}

/// A peer no other attempt in this binary used: the per-IP tier never counts two attempts
/// together.
fn fresh_peer() -> std::net::SocketAddr {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let [high, low] = n.to_be_bytes();
    std::net::SocketAddr::from(([10, 77, high, low], 40_000))
}

#[actix_web::test]
async fn yggdrasil_authenticate_rate_limit_uses_protocol_error_body() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let first_resp = ygg_authenticate_attempt(&app, "limited@example.com").await;
    assert_yggdrasil_error(first_resp, 403, "ForbiddenOperationException").await;

    let different_user_resp = ygg_authenticate_attempt(&app, "other@example.com").await;
    assert_yggdrasil_error(different_user_resp, 403, "ForbiddenOperationException").await;

    let limited_resp = ygg_authenticate_attempt(&app, " LIMITED@example.com ").await;
    assert_yggdrasil_rate_limited(limited_resp).await;
}

#[actix_web::test]
async fn yggdrasil_signout_rate_limit_uses_protocol_error_body() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let first_resp = ygg_signout_attempt(&app, "limited@example.com").await;
    assert_yggdrasil_error(first_resp, 403, "ForbiddenOperationException").await;

    let different_user_resp = ygg_signout_attempt(&app, "other@example.com").await;
    assert_yggdrasil_error(different_user_resp, 403, "ForbiddenOperationException").await;

    let limited_resp = ygg_signout_attempt(&app, " LIMITED@example.com ").await;
    assert_yggdrasil_rate_limited(limited_resp).await;
}

#[actix_web::test]
async fn yggdrasil_authenticate_and_signout_take_from_one_identifier_bucket() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let authenticate_first = ygg_authenticate_attempt(&app, "shared@example.com").await;
    assert_yggdrasil_error(authenticate_first, 403, "ForbiddenOperationException").await;

    let signout_limited = ygg_signout_attempt(&app, "shared@example.com").await;
    assert_yggdrasil_rate_limited(signout_limited).await;

    let other_identifier = ygg_signout_attempt(&app, "other@example.com").await;
    assert_yggdrasil_error(other_identifier, 403, "ForbiddenOperationException").await;
}

#[actix_web::test]
async fn yggdrasil_rate_limit_can_be_disabled_without_changing_protocol_errors() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    let first = ygg_authenticate_attempt(&app, "disabled@example.com").await;
    assert_yggdrasil_error(first, 403, "ForbiddenOperationException").await;

    let second = ygg_authenticate_attempt(&app, "disabled@example.com").await;
    assert_yggdrasil_error(second, 403, "ForbiddenOperationException").await;
}

#[actix_web::test]
async fn yggdrasil_authenticate_refused_before_the_password_takes_no_attempt() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let invalid_agent = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr(fresh_peer())
        .set_json(serde_json::json!({
            "username": "edge@example.com",
            "password": "wrong-password",
            "agent": { "name": "Minecraft", "version": 2 }
        }))
        .to_request();
    let invalid_agent_resp = test::call_service(&app, invalid_agent).await;
    assert_yggdrasil_error(invalid_agent_resp, 400, "IllegalArgumentException").await;

    let checked = ygg_authenticate_attempt(&app, "edge@example.com").await;
    assert_yggdrasil_error(checked, 403, "ForbiddenOperationException").await;
}

async fn ygg_authenticate_attempt<S, B>(
    app: &S,
    username: &str,
) -> actix_web::dev::ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody + 'static,
{
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr(fresh_peer())
        .set_json(serde_json::json!({
            "username": username,
            "password": "wrong-password",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    test::call_service(app, req).await
}

async fn ygg_signout_attempt<S, B>(app: &S, username: &str) -> actix_web::dev::ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody + 'static,
{
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/signout")
        .peer_addr(fresh_peer())
        .set_json(serde_json::json!({
            "username": username,
            "password": "wrong-password"
        }))
        .to_request();
    test::call_service(app, req).await
}

async fn assert_yggdrasil_error<B>(
    resp: actix_web::dev::ServiceResponse<B>,
    status: u16,
    error_name: &str,
) where
    B: actix_web::body::MessageBody + 'static,
{
    assert_eq!(resp.status(), status);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], error_name);
    assert!(body["errorMessage"].is_string());
    assert!(body.get("code").is_none());
    assert!(body.get("msg").is_none());
    assert!(body.get("data").is_none());
}

async fn assert_yggdrasil_rate_limited<B>(resp: actix_web::dev::ServiceResponse<B>)
where
    B: actix_web::body::MessageBody + 'static,
{
    assert_eq!(resp.status(), 429);
    let retry_after = resp
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .expect("Retry-After should be a numeric number of seconds");
    assert!(retry_after > 0);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], "TooManyRequestsException");
    assert!(
        body["errorMessage"]
            .as_str()
            .unwrap()
            .contains("Too many requests")
    );
    assert!(body.get("code").is_none());
    assert!(body.get("msg").is_none());
    assert!(body.get("data").is_none());
}
