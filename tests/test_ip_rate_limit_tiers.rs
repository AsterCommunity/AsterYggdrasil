//! Per-IP `public` and `api` tiers: anonymous site reads and the
//! session-authenticated site API, the admin API included, answer `429` with
//! `Retry-After` once a client IP exceeds its tier, each tier is one bucket per
//! client IP shared by its
//! routes and independent of the other tiers, the limit follows
//! `rate_limit.enabled`, forwarding headers count only from trusted proxies,
//! launcher/game-server protocol traffic and texture previews are never
//! limited, and the limit runs before authentication and the handler.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use std::num::{NonZeroU32, NonZeroU64};

use actix_web::http::{Method, StatusCode};
use actix_web::test;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::config::RateLimitConfig;
use aster_yggdrasil::runtime::AppState;
use serde_json::Value;

/// Requests admitted per tier before the next one is rejected.
const BURST: u32 = 3;
/// Refill period of the tiers under test; long enough that no token refills
/// while a test runs.
const PERIOD_SECS: u64 = 60;

fn tier(burst: u32) -> aster_forge_cache::GcraLimitConfig {
    aster_forge_cache::GcraLimitConfig::new(
        NonZeroU64::new(PERIOD_SECS).unwrap(),
        NonZeroU32::new(burst).unwrap(),
    )
    .unwrap()
}

/// `public` and `api` tiers of [`BURST`] requests per minute; `auth` keeps
/// its default so login and setup work for the fixtures.
async fn setup_with_tiers(enabled: bool, trusted_proxies: &[&str]) -> AppState {
    let trusted_proxies = aster_forge_utils::net::TrustedProxies::parse(trusted_proxies).unwrap();
    common::setup_with_config(|config| {
        config.rate_limit = RateLimitConfig {
            enabled,
            public: tier(BURST),
            api: tier(BURST),
            ..Default::default()
        };
        config.network_trust.trusted_proxies = trusted_proxies;
    })
    .await
}

#[derive(Clone, Copy, Debug)]
struct Endpoint {
    method: &'static str,
    uri: &'static str,
    body: Option<&'static str>,
}

const fn get(uri: &'static str) -> Endpoint {
    Endpoint {
        method: "GET",
        uri,
        body: None,
    }
}

const fn with_body(method: &'static str, uri: &'static str, body: &'static str) -> Endpoint {
    Endpoint {
        method,
        uri,
        body: Some(body),
    }
}

const LIBRARY_TEXTURES: Endpoint = get("/api/v1/texture-library/textures");
const FRONTEND_CONFIG: Endpoint = get("/api/v1/public/frontend-config");
const ACCOUNT_OVERVIEW: Endpoint = get("/api/v1/account/overview");
const WARDROBE_TEXTURES: Endpoint = get("/api/v1/wardrobe/textures");
const LOGIN: Endpoint = with_body(
    "POST",
    "/api/v1/auth/login",
    r#"{"identifier":"nobody","password":"wrong-password"}"#,
);
const YGGDRASIL_UPLOAD: &str =
    "/api/yggdrasil/api/user/profile/0123456789abcdef0123456789abcdef/skin";

/// Anonymous reads behind the `public` tier.
const PUBLIC_LIMITED: &[Endpoint] = &[
    LIBRARY_TEXTURES,
    get("/api/v1/texture-library/tags"),
    get("/api/v1/texture-library/textures/1"),
    FRONTEND_CONFIG,
    get("/api/v1/auth/check"),
    get("/api/v1/auth/captcha/policy"),
    get("/api/v1/auth/external-auth/providers"),
    get("/api/v1/auth/external-auth/oidc/providers"),
];

/// Session-authenticated routes behind the `api` tier, the admin API included
/// (requests here carry no credentials, so the admitted ones fail
/// authentication).
const API_LIMITED: &[Endpoint] = &[
    ACCOUNT_OVERVIEW,
    get("/api/v1/account/audit-logs"),
    get("/api/v1/permissions"),
    get("/api/v1/profiles/minecraft"),
    WARDROBE_TEXTURES,
    with_body("POST", "/api/v1/texture-library/textures/1/copy", "{}"),
    with_body(
        "POST",
        "/api/v1/texture-library/textures/1/reports",
        r#"{"reason":"other"}"#,
    ),
    get("/api/v1/auth/me"),
    with_body("POST", "/api/v1/auth/refresh", "{}"),
    with_body("POST", "/api/v1/auth/logout", "{}"),
    with_body("PATCH", "/api/v1/auth/profile", r#"{"display_name":"x"}"#),
    get("/api/v1/auth/sessions"),
    get("/api/v1/auth/passkeys"),
    with_body("POST", "/api/v1/auth/passkeys/register/start", "{}"),
    get("/api/v1/auth/external-auth/links"),
    get("/api/v1/admin/overview"),
    get("/api/v1/admin/audit-logs"),
    with_body("POST", "/api/v1/admin/tasks/cleanup", "{}"),
];

/// Launcher and game-server protocol traffic plus generated previews: no
/// per-IP tier.
const EXEMPT: &[Endpoint] = &[
    get("/api/yggdrasil"),
    with_body(
        "POST",
        "/api/yggdrasil/authserver/validate",
        r#"{"accessToken":"0123456789abcdef0123456789abcdef"}"#,
    ),
    with_body(
        "POST",
        "/api/yggdrasil/authserver/refresh",
        r#"{"accessToken":"0123456789abcdef0123456789abcdef","clientToken":"client"}"#,
    ),
    get("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=player&serverId=server"),
    get("/api/yggdrasil/sessionserver/session/minecraft/profile/0123456789abcdef0123456789abcdef"),
    with_body(
        "POST",
        "/api/yggdrasil/api/profiles/minecraft",
        r#"["player"]"#,
    ),
    get("/api/yggdrasil/textures/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
    get(
        "/api/v1/texture-previews/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/front.png",
    ),
];

fn request(endpoint: Endpoint, peer: &str) -> test::TestRequest {
    let mut req = crate::common::request::default()
        .method(Method::from_bytes(endpoint.method.as_bytes()).unwrap())
        .uri(endpoint.uri)
        .peer_addr(peer.parse().unwrap());
    if let Some(body) = endpoint.body {
        req = req
            .insert_header(("Content-Type", "application/json"))
            .set_payload(body);
    }
    req
}

/// Sends a request and returns the status, `Retry-After`, and JSON body
/// (`Null` when the body is not JSON). Errors raised by middleware (for
/// example `JwtAuth`) are rendered like the server would.
async fn send<S, B>(app: &S, req: test::TestRequest) -> (StatusCode, Option<u64>, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let response = match test::try_call_service(app, req.to_request()).await {
        Ok(response) => response,
        Err(error) => {
            let response = error.error_response();
            return (response.status(), None, Value::Null);
        }
    };
    let status = response.status();
    let retry_after = response
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok());
    let body = test::read_body(response).await;
    (
        status,
        retry_after,
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    )
}

/// A rejection by a `PERIOD_SECS` tier right after the burst: `429`, the API
/// envelope, and a `Retry-After` of (almost) one full refill period, since no
/// token has refilled yet.
fn assert_web_limited(
    context: &str,
    (status, retry_after, body): &(StatusCode, Option<u64>, Value),
) {
    assert_eq!(*status, StatusCode::TOO_MANY_REQUESTS, "{context}: {body}");
    assert!(
        matches!(retry_after, Some(seconds) if (PERIOD_SECS - 5..=PERIOD_SECS).contains(seconds)),
        "{context}: Retry-After must be the time to the next refill: {retry_after:?}"
    );
    assert_eq!(
        body["code"],
        AsterErrorCode::RateLimited.as_str(),
        "{context}"
    );
    assert_eq!(body["error"]["retryable"], true, "{context}");
}

fn assert_admitted(context: &str, (status, retry_after, body): &(StatusCode, Option<u64>, Value)) {
    assert_ne!(*status, StatusCode::TOO_MANY_REQUESTS, "{context}: {body}");
    assert!(
        retry_after.is_none(),
        "{context}: admitted responses carry no Retry-After"
    );
}

/// Sends `BURST - 1` (limit - 1) and the `BURST`th (limit) request, all
/// admitted, then the `BURST + 1`th (limit + 1), which must be rejected.
async fn assert_tier_boundary<S, B>(app: &S, endpoint: Endpoint, peer: &str)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    for attempt in 1..=BURST {
        let response = send(app, request(endpoint, peer)).await;
        assert_admitted(
            &format!("{endpoint:?} request {attempt}/{BURST}"),
            &response,
        );
    }
    let rejected = send(app, request(endpoint, peer)).await;
    assert_web_limited(&format!("{endpoint:?} request {}", BURST + 1), &rejected);
}

#[actix_web::test]
async fn every_public_read_is_behind_the_public_tier() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);

    for (index, endpoint) in PUBLIC_LIMITED.iter().enumerate() {
        // A fresh client per endpoint: the endpoints share one bucket.
        let peer = format!("198.51.100.{}:12345", index + 1);
        assert_tier_boundary(&app, *endpoint, &peer).await;
    }
}

#[actix_web::test]
async fn every_authenticated_site_route_is_behind_the_api_tier() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);

    for (index, endpoint) in API_LIMITED.iter().enumerate() {
        let peer = format!("198.51.100.{}:12345", index + 31);
        assert_tier_boundary(&app, *endpoint, &peer).await;
    }
}

/// Admitted authenticated requests succeed normally; the one past the burst
/// is rejected even with valid credentials.
#[actix_web::test]
async fn authenticated_requests_are_served_until_the_api_tier_is_exhausted() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    let peer = "198.51.100.60:12345";

    for attempt in 1..=BURST {
        let (status, _, body) = send(
            &app,
            request(ACCOUNT_OVERVIEW, peer).insert_header(common::bearer_header(&token)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "request {attempt}: {body}");
    }
    let rejected = send(
        &app,
        request(ACCOUNT_OVERVIEW, peer).insert_header(common::bearer_header(&token)),
    )
    .await;
    assert_web_limited("authenticated account overview", &rejected);
}

/// The Yggdrasil texture upload/delete API uses the `api` thresholds but its
/// own bucket, and rejects with the protocol body.
#[actix_web::test]
async fn yggdrasil_texture_api_uses_api_thresholds_with_the_protocol_body() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.70:12345";

    for (attempt, method) in ["PUT", "DELETE", "PUT"].into_iter().enumerate() {
        let (status, retry_after, body) = send(
            &app,
            crate::common::request::default()
                .method(Method::from_bytes(method.as_bytes()).unwrap())
                .uri(YGGDRASIL_UPLOAD)
                .peer_addr(peer.parse().unwrap()),
        )
        .await;
        assert_ne!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "{method} {attempt}: {body}"
        );
        assert!(retry_after.is_none());
    }
    let (status, retry_after, body) = send(
        &app,
        crate::common::request::delete()
            .uri(YGGDRASIL_UPLOAD)
            .peer_addr(peer.parse().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(
        matches!(retry_after, Some(seconds) if (PERIOD_SECS - 5..=PERIOD_SECS).contains(&seconds)),
        "{retry_after:?}"
    );
    assert_eq!(body["error"], "TooManyRequestsException");
    assert!(
        body.get("code").is_none(),
        "no API envelope on the protocol"
    );

    // The site `api` bucket of the same client is untouched.
    let (status, ..) = send(&app, request(ACCOUNT_OVERVIEW, peer)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Within a tier every route draws from one bucket per client IP, the admin API
/// and the rest of the signed-in API alike; across tiers (`public`, `api`,
/// `auth`) the buckets are independent, and another client IP has its own.
#[actix_web::test]
async fn tiers_share_one_bucket_within_and_are_isolated_between() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(app);
    let peer = "198.51.100.80:12345";

    for _ in 0..BURST {
        assert_admitted(
            "library",
            &send(&app, request(LIBRARY_TEXTURES, peer)).await,
        );
    }
    let other_public_route = send(&app, request(FRONTEND_CONFIG, peer)).await;
    assert_web_limited("another public route, same client", &other_public_route);

    let (status, ..) = send(&app, request(ACCOUNT_OVERVIEW, peer)).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "api bucket is independent"
    );
    let (status, ..) = send(&app, request(LOGIN, peer)).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "auth bucket is independent"
    );
    let (status, ..) = send(
        &app,
        request(get("/api/v1/admin/users"), peer)
            .insert_header(common::bearer_header(&admin_token)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the admin API draws from the api bucket"
    );

    // The overview and the admin request took two of the api bucket's tokens.
    for _ in 2..BURST {
        assert_admitted(
            "wardrobe",
            &send(&app, request(WARDROBE_TEXTURES, peer)).await,
        );
    }
    let other_api_route = send(&app, request(get("/api/v1/profiles/minecraft"), peer)).await;
    assert_web_limited("another api route, same client", &other_api_route);
    let (status, ..) = send(&app, request(LOGIN, peer)).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "auth bucket still independent"
    );

    let other_client = "198.51.100.81:12345";
    assert_admitted(
        "public, other client",
        &send(&app, request(FRONTEND_CONFIG, other_client)).await,
    );
    assert_admitted(
        "api, other client",
        &send(&app, request(ACCOUNT_OVERVIEW, other_client)).await,
    );
}

/// One admin page loads several lists at once: with the default tiers, a burst
/// of admin reads well past the old write tier's 10 stays under the api tier.
#[actix_web::test]
async fn an_admin_page_burst_stays_under_the_default_api_tier() {
    let state = common::setup_with_config(|config| {
        config.rate_limit = RateLimitConfig {
            enabled: true,
            ..Default::default()
        };
    })
    .await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    let peer = "198.51.100.90:12345";

    for attempt in 1..=30 {
        let endpoint = [
            get("/api/v1/admin/overview"),
            get("/api/v1/admin/users"),
            get("/api/v1/admin/audit-logs"),
            get("/api/v1/admin/tasks"),
            get("/api/v1/admin/config"),
        ][attempt % 5];
        let (status, retry_after, body) = send(
            &app,
            request(endpoint, peer).insert_header(common::bearer_header(&token)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{endpoint:?} {attempt}: {body}");
        assert!(retry_after.is_none());
    }
}

/// Launcher and game-server traffic and the texture previews stay unlimited,
/// and do not drain the public or api buckets.
#[actix_web::test]
async fn protocol_traffic_and_previews_are_never_limited() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.90:12345";

    for endpoint in EXEMPT {
        for _ in 0..(BURST * 3) {
            let response = send(&app, request(*endpoint, peer)).await;
            assert_admitted(&format!("{endpoint:?} must stay unlimited"), &response);
        }
    }
    assert_admitted(
        "public bucket untouched",
        &send(&app, request(LIBRARY_TEXTURES, peer)).await,
    );
    assert_admitted(
        "api bucket untouched",
        &send(&app, request(ACCOUNT_OVERVIEW, peer)).await,
    );
}

/// With `rate_limit.enabled = false` neither tier limits.
#[actix_web::test]
async fn public_and_api_tiers_follow_the_rate_limit_switch() {
    let state = setup_with_tiers(false, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.100:12345";

    for endpoint in [
        LIBRARY_TEXTURES,
        FRONTEND_CONFIG,
        ACCOUNT_OVERVIEW,
        WARDROBE_TEXTURES,
    ] {
        for _ in 0..(BURST * 2) {
            let response = send(&app, request(endpoint, peer)).await;
            assert_admitted(&format!("{endpoint:?} while disabled"), &response);
        }
    }
}

/// Forwarding headers from an untrusted peer do not open new buckets; the
/// same headers from a trusted proxy key the bucket by the forwarded client.
#[actix_web::test]
async fn only_trusted_proxies_choose_the_public_and_api_bucket() {
    let state = setup_with_tiers(true, &["10.0.0.0/8"]).await;
    let app = create_test_app!(state);

    for endpoint in [LIBRARY_TEXTURES, ACCOUNT_OVERVIEW] {
        let untrusted = "198.51.100.110:12345";
        for attempt in 0..BURST {
            let forwarded = format!("203.0.113.{}", attempt + 1);
            assert_admitted(
                "untrusted",
                &send(
                    &app,
                    request(endpoint, untrusted).insert_header(("X-Forwarded-For", forwarded)),
                )
                .await,
            );
        }
        let spoofed = send(
            &app,
            request(endpoint, untrusted).insert_header(("X-Forwarded-For", "203.0.113.99")),
        )
        .await;
        assert_web_limited(
            &format!("{endpoint:?}: an untrusted peer's forwarded IP must not change the bucket"),
            &spoofed,
        );

        let proxy = "10.0.0.5:40000";
        for _ in 0..BURST {
            assert_admitted(
                "trusted",
                &send(
                    &app,
                    request(endpoint, proxy).insert_header(("X-Forwarded-For", "203.0.113.10")),
                )
                .await,
            );
        }
        let same_client = send(
            &app,
            request(endpoint, proxy).insert_header(("X-Forwarded-For", "203.0.113.10")),
        )
        .await;
        assert_web_limited(
            &format!("{endpoint:?}: the forwarded client's bucket is exhausted"),
            &same_client,
        );
        assert_admitted(
            &format!("{endpoint:?}: another client behind the trusted proxy has its own bucket"),
            &send(
                &app,
                request(endpoint, proxy).insert_header(("X-Forwarded-For", "203.0.113.11")),
            )
            .await,
        );
    }
}

/// The `api` tier runs before authentication: an over-limit client gets
/// `429` whether or not its credentials are valid, so no token verification
/// or session lookup is done for it (`JwtAuth`-wrapped and handler-checked
/// routes alike).
#[actix_web::test]
async fn api_limit_runs_before_authentication() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.120:12345";
    let links = get("/api/v1/auth/external-auth/links");

    for _ in 0..BURST {
        let (status, ..) = send(&app, request(links, peer)).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "JwtAuth answers within the burst"
        );
    }
    let limited = send(&app, request(links, peer)).await;
    assert_web_limited("JwtAuth-wrapped route past the burst", &limited);
    let limited = send(
        &app,
        request(links, peer).insert_header(common::bearer_header("not-a-valid-token")),
    )
    .await;
    assert_web_limited("an invalid token is not even inspected", &limited);
}

/// A request rejected by the `api` tier never reaches the handler: the
/// over-limit profile update is not applied.
#[actix_web::test]
async fn api_rejections_have_no_side_effects() {
    let state = setup_with_tiers(true, &[]).await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);
    let peer = "198.51.100.130:12345";
    let patch = |name: &str| {
        crate::common::request::patch()
            .uri("/api/v1/auth/profile")
            .peer_addr(peer.parse().unwrap())
            .insert_header(common::bearer_header(&token))
            .set_json(serde_json::json!({ "display_name": name }))
    };

    for attempt in 1..=BURST {
        let (status, _, body) = send(&app, patch(&format!("admitted-{attempt}"))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let limited = send(&app, patch("rejected")).await;
    assert_web_limited("profile update past the burst", &limited);

    let admin = common::accounts::account_by_identifier(&state, "admin")
        .await
        .expect("admin should exist");
    let profile = admin.profile();
    assert_eq!(
        profile.display_name.as_deref(),
        Some(format!("admitted-{BURST}").as_str()),
        "the rejected update must not be applied"
    );
}
