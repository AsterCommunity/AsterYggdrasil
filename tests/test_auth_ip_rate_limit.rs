//! Per-IP `auth` tier on the credential and auth-flow endpoints: every wired
//! endpoint answers `429` with `Retry-After` once the client IP exceeds the
//! tier, the exempt endpoints (launcher token traffic, session refresh) never
//! do, the limit follows `rate_limit.enabled`, forwarding headers count only
//! from trusted proxies, and the limit runs before the captcha, the
//! per-username Yggdrasil bucket and the per-account login backoff.

#[macro_use]
mod common;

use std::num::{NonZeroU32, NonZeroU64};

use actix_web::http::{Method, StatusCode};
use actix_web::test;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::config::{RateLimitConfig, RateLimitTier};
use aster_yggdrasil::runtime::AppState;
use serde_json::{Value, json};

const TRUSTED_PROXY: &str = "10.0.0.5:40000";

/// An `auth` tier of one request per minute, so the second request from an
/// IP is always over the limit; the backoff needs the memory cache.
async fn setup_with_ip_limit(enabled: bool, trusted_proxies: &[&str]) -> AppState {
    let base = common::setup().await;
    let mut config = (*base.config).clone();
    config.rate_limit = RateLimitConfig {
        enabled,
        auth: RateLimitTier {
            seconds_per_request: NonZeroU64::new(60).unwrap(),
            burst_size: NonZeroU32::new(1).unwrap(),
        },
        ..Default::default()
    };
    config.network_trust.trusted_proxies =
        aster_forge_utils::net::TrustedProxies::parse(trusted_proxies).unwrap();
    let cache = aster_forge_cache::create_cache(
        &aster_forge_cache::CacheConfig {
            backend: "memory".to_string(),
            default_ttl: 60,
            ..Default::default()
        },
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    // One time source for the rate limiter and the auth runtimes, as startup builds them.
    let time_source: std::sync::Arc<dyn aster_forge_utils::time::TimeSource> =
        std::sync::Arc::new(aster_forge_utils::time::SystemClock);
    let rate_limiter = common::memory_rate_limiter(cache.clone(), time_source.clone()).await;
    // The login failure backoff lives in the auth runtimes, on this cache.
    let runtime_config = common::auth::install_runtime_config(
        &base.forge_stores,
        &config,
        cache.clone(),
        time_source,
    )
    .await;
    let state = common::rebuild_state(&base, |parts| {
        parts.config = std::sync::Arc::new(config);
        parts.runtime_config = runtime_config;
        parts.cache = cache;
        parts.rate_limiter = rate_limiter;
        parts.mail_sender = aster_forge_mail::memory_sender();
        parts.metrics = aster_forge_metrics::NoopMetrics::arc();
    });
    let saved = state
        .forge_stores
        .system_config
        .upsert(aster_forge_config::SystemConfigUpsert {
            key: aster_yggdrasil::config::definitions::PUBLIC_SITE_URL_KEY,
            value: r#"["http://localhost"]"#,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .expect("public_site_url config should update");
    state.runtime_config().apply(saved);
    state
}

/// One endpoint request: method, URI and optional JSON body.
#[derive(Clone, Copy, Debug)]
struct Endpoint {
    method: &'static str,
    uri: &'static str,
    body: Option<&'static str>,
}

const fn post(uri: &'static str, body: &'static str) -> Endpoint {
    Endpoint {
        method: "POST",
        uri,
        body: Some(body),
    }
}

const fn get(uri: &'static str) -> Endpoint {
    Endpoint {
        method: "GET",
        uri,
        body: None,
    }
}

const LOGIN: Endpoint = post(
    "/api/v1/auth/login",
    r#"{"identifier":"nobody","password":"wrong-password"}"#,
);

/// Site endpoints behind the `auth` tier (API envelope on rejection).
const WEB_LIMITED: &[Endpoint] = &[
    post(
        "/api/v1/auth/setup",
        r#"{"username":"admin","email":"admin@example.com","password":"short"}"#,
    ),
    LOGIN,
    post(
        "/api/v1/auth/register",
        r#"{"username":"newbie","email":"newbie@example.com","password":"password1234"}"#,
    ),
    post("/api/v1/auth/register/resend", r#"{"identifier":"newbie"}"#),
    get("/api/v1/auth/contact-verification/confirm?token=missing"),
    post(
        "/api/v1/auth/password/reset/request",
        r#"{"email":"nobody@example.com"}"#,
    ),
    post(
        "/api/v1/auth/password/reset/confirm",
        r#"{"token":"missing","new_password":"password1234"}"#,
    ),
    Endpoint {
        method: "PUT",
        uri: "/api/v1/auth/password",
        body: Some(r#"{"current_password":"wrong","new_password":"password1234"}"#),
    },
    get("/api/v1/auth/invitations/missing"),
    post(
        "/api/v1/auth/invitations/missing/accept",
        r#"{"username":"invitee","password":"password1234"}"#,
    ),
    post(
        "/api/v1/auth/email/change",
        r#"{"new_email":"next@example.com"}"#,
    ),
    post("/api/v1/auth/email/change/resend", "{}"),
    post("/api/v1/auth/passkeys/login/start", "{}"),
    post("/api/v1/auth/passkeys/login/finish", "{}"),
    post(
        "/api/v1/auth/external-auth/email-verification/start",
        r#"{"email":"nobody@example.com"}"#,
    ),
    get("/api/v1/auth/external-auth/email-verification/confirm?token=missing"),
    post(
        "/api/v1/auth/external-auth/password-link",
        r#"{"identifier":"nobody","password":"wrong-password"}"#,
    ),
    post("/api/v1/auth/external-auth/oidc/missing/start", "{}"),
    get("/api/v1/auth/external-auth/oidc/missing/callback?code=c&state=s"),
];

/// Yggdrasil endpoints behind the `auth` tier (protocol body on rejection).
const AUTHENTICATE: &str = "/api/yggdrasil/authserver/authenticate";
const SIGNOUT: &str = "/api/yggdrasil/authserver/signout";
const YGGDRASIL_LIMITED: &[&str] = &[AUTHENTICATE, SIGNOUT];

/// A wrong-password request to a Yggdrasil password endpoint. Callers vary
/// `username` whenever the per-username bucket (same `auth` thresholds) must
/// not be the one that rejects.
fn ygg_password_request(path: &str, username: &str, peer: &str) -> test::TestRequest {
    let body = if path == AUTHENTICATE {
        json!({
            "username": username,
            "password": "wrong-password",
            "agent": { "name": "Minecraft", "version": 1 }
        })
    } else {
        json!({ "username": username, "password": "wrong-password" })
    };
    test::TestRequest::post()
        .uri(path)
        .peer_addr(peer.parse().unwrap())
        .set_json(body)
}

/// Endpoints off the `auth` tier: launcher token traffic (no tier at all) and
/// session upkeep and bootstrap reads (the looser `api` and `public` tiers,
/// covered by `test_ip_rate_limit_tiers`).
const EXEMPT: &[Endpoint] = &[
    post(
        "/api/yggdrasil/authserver/refresh",
        r#"{"accessToken":"0123456789abcdef0123456789abcdef","clientToken":"client"}"#,
    ),
    post(
        "/api/yggdrasil/authserver/validate",
        r#"{"accessToken":"0123456789abcdef0123456789abcdef","clientToken":"client"}"#,
    ),
    post(
        "/api/yggdrasil/authserver/invalidate",
        r#"{"accessToken":"0123456789abcdef0123456789abcdef","clientToken":"client"}"#,
    ),
    get("/api/yggdrasil"),
    post("/api/v1/auth/refresh", r#"{"refresh_token":"missing"}"#),
    post("/api/v1/auth/logout", "{}"),
    get("/api/v1/auth/check"),
    get("/api/v1/auth/captcha/policy"),
];

fn request(endpoint: Endpoint, peer: &str) -> test::TestRequest {
    let mut req = test::TestRequest::default()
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
            let status = response.status();
            return (status, None, Value::Null);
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

fn assert_web_limited(
    endpoint: Endpoint,
    (status, retry_after, body): &(StatusCode, Option<u64>, Value),
) {
    assert_eq!(
        *status,
        StatusCode::TOO_MANY_REQUESTS,
        "{endpoint:?}: {body}"
    );
    assert!(
        matches!(retry_after, Some(1..=60)),
        "{endpoint:?} must carry Retry-After within the tier period: {retry_after:?}"
    );
    assert_eq!(
        body["code"],
        AsterErrorCode::RateLimited.as_str(),
        "{endpoint:?}"
    );
}

fn assert_yggdrasil_limited(
    endpoint: &str,
    (status, retry_after, body): &(StatusCode, Option<u64>, Value),
) {
    assert_eq!(
        *status,
        StatusCode::TOO_MANY_REQUESTS,
        "{endpoint:?}: {body}"
    );
    assert!(
        matches!(retry_after, Some(1..=60)),
        "{endpoint:?} must carry Retry-After within the tier period: {retry_after:?}"
    );
    assert_eq!(body["error"], "TooManyRequestsException", "{endpoint:?}");
    assert!(body.get("code").is_none(), "{endpoint:?}: no API envelope");
}

/// Every listed site endpoint is behind the tier: the second request from
/// one IP is rejected with the API envelope and `Retry-After`.
#[actix_web::test]
async fn every_web_auth_endpoint_is_ip_limited() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state);

    for (index, endpoint) in WEB_LIMITED.iter().enumerate() {
        // A fresh client per endpoint: the endpoints share one bucket.
        let peer = format!("198.51.100.{}:12345", index + 1);
        let (first, ..) = send(&app, request(*endpoint, &peer)).await;
        assert_ne!(
            first,
            StatusCode::TOO_MANY_REQUESTS,
            "{endpoint:?}: the first request is within the burst"
        );
        let limited = send(&app, request(*endpoint, &peer)).await;
        assert_web_limited(*endpoint, &limited);
    }
}

/// `authenticate` and `signout` are behind the tier and reject with the
/// protocol body. Each request uses a fresh username, so only the IP limit
/// can reject the second one.
#[actix_web::test]
async fn yggdrasil_password_endpoints_are_ip_limited_with_the_protocol_body() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state);

    for (index, path) in YGGDRASIL_LIMITED.iter().enumerate() {
        let peer = format!("198.51.100.{}:12345", index + 101);
        let (first, ..) = send(&app, ygg_password_request(path, "one@example.com", &peer)).await;
        assert_eq!(first, StatusCode::FORBIDDEN, "{path}");
        let limited = send(&app, ygg_password_request(path, "two@example.com", &peer)).await;
        assert_yggdrasil_limited(path, &limited);
    }
}

/// The site and Yggdrasil tiers share one bucket per IP each: switching
/// endpoints within a surface buys nothing, but a player who signs in to the
/// site keeps the launcher's budget.
#[actix_web::test]
async fn web_and_yggdrasil_auth_buckets_are_shared_within_and_separate_between() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.150:12345";

    let (login, ..) = send(&app, request(LOGIN, peer)).await;
    assert_eq!(login, StatusCode::UNAUTHORIZED);
    let register = send(&app, request(WEB_LIMITED[2], peer)).await;
    assert_web_limited(WEB_LIMITED[2], &register);

    let (authenticate, ..) = send(
        &app,
        ygg_password_request(AUTHENTICATE, "one@example.com", peer),
    )
    .await;
    assert_eq!(
        authenticate,
        StatusCode::FORBIDDEN,
        "separate Yggdrasil bucket"
    );
    let signout = send(&app, ygg_password_request(SIGNOUT, "two@example.com", peer)).await;
    assert_yggdrasil_limited(SIGNOUT, &signout);
}

/// Launcher token traffic (`refresh`, `validate`, `invalidate`), the site
/// session refresh and the bootstrap reads are not on the `auth` tier: they
/// stay admitted past its burst and do not drain its bucket.
#[actix_web::test]
async fn exempt_endpoints_are_not_ip_limited() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.160:12345";

    for endpoint in EXEMPT {
        for _ in 0..5 {
            let (status, _, body) = send(&app, request(*endpoint, peer)).await;
            assert_ne!(
                status,
                StatusCode::TOO_MANY_REQUESTS,
                "{endpoint:?} must stay unlimited: {body}"
            );
        }
    }
    let (login, ..) = send(&app, request(LOGIN, peer)).await;
    assert_eq!(
        login,
        StatusCode::UNAUTHORIZED,
        "the auth bucket is untouched"
    );
    let (authenticate, ..) = send(
        &app,
        ygg_password_request(AUTHENTICATE, "one@example.com", peer),
    )
    .await;
    assert_eq!(
        authenticate,
        StatusCode::FORBIDDEN,
        "the Yggdrasil bucket is untouched"
    );
}

/// With `rate_limit.enabled = false` no endpoint is IP limited.
#[actix_web::test]
async fn ip_limit_follows_the_rate_limit_switch() {
    let state = setup_with_ip_limit(false, &[]).await;
    let app = create_test_app!(state);
    let peer = "198.51.100.170:12345";

    for endpoint in WEB_LIMITED {
        for _ in 0..3 {
            let (status, _, body) = send(&app, request(*endpoint, peer)).await;
            assert_ne!(
                status,
                StatusCode::TOO_MANY_REQUESTS,
                "{endpoint:?} must not be limited while disabled: {body}"
            );
        }
    }
    for path in YGGDRASIL_LIMITED {
        for _ in 0..3 {
            let (status, _, body) =
                send(&app, ygg_password_request(path, "same@example.com", peer)).await;
            assert_eq!(
                status,
                StatusCode::FORBIDDEN,
                "{path} must not be limited while disabled: {body}"
            );
        }
    }
}

/// Forwarding headers from an untrusted peer do not open new buckets; the
/// same headers from a trusted proxy key the bucket by the forwarded client.
#[actix_web::test]
async fn only_trusted_proxies_choose_the_bucket() {
    let state = setup_with_ip_limit(true, &["10.0.0.0/8"]).await;
    let app = create_test_app!(state);
    // Fresh identifiers per request keep the per-username Yggdrasil bucket
    // and the login backoff out of the picture.
    let mut sequence = 0_u32;
    let mut login_or_authenticate = |surface: &str, peer: &str| {
        sequence += 1;
        if surface == "web" {
            test::TestRequest::post()
                .uri(LOGIN.uri)
                .peer_addr(peer.parse().unwrap())
                .set_json(json!({ "identifier": format!("user{sequence}"), "password": "wrong" }))
        } else {
            ygg_password_request(AUTHENTICATE, &format!("user{sequence}@example.com"), peer)
        }
    };

    for surface in ["web", "yggdrasil"] {
        let untrusted = "198.51.100.180:12345";
        let (first, ..) = send(
            &app,
            login_or_authenticate(surface, untrusted)
                .insert_header(("X-Forwarded-For", "203.0.113.1"))
                .insert_header(("X-Real-IP", "203.0.113.1")),
        )
        .await;
        assert_ne!(first, StatusCode::TOO_MANY_REQUESTS, "{surface}");
        let (second, ..) = send(
            &app,
            login_or_authenticate(surface, untrusted)
                .insert_header(("X-Forwarded-For", "203.0.113.2"))
                .insert_header(("X-Real-IP", "203.0.113.2")),
        )
        .await;
        assert_eq!(
            second,
            StatusCode::TOO_MANY_REQUESTS,
            "{surface}: an untrusted peer's forwarded IP must not change the bucket"
        );

        let (first, ..) = send(
            &app,
            login_or_authenticate(surface, TRUSTED_PROXY)
                .insert_header(("X-Forwarded-For", "203.0.113.10")),
        )
        .await;
        assert_ne!(first, StatusCode::TOO_MANY_REQUESTS, "{surface}");
        let (same_client, ..) = send(
            &app,
            login_or_authenticate(surface, TRUSTED_PROXY)
                .insert_header(("X-Forwarded-For", "203.0.113.10")),
        )
        .await;
        assert_eq!(
            same_client,
            StatusCode::TOO_MANY_REQUESTS,
            "{surface}: the forwarded client's bucket is exhausted"
        );
        let (other_client, ..) = send(
            &app,
            login_or_authenticate(surface, TRUSTED_PROXY)
                .insert_header(("X-Forwarded-For", "203.0.113.11")),
        )
        .await;
        assert_ne!(
            other_client,
            StatusCode::TOO_MANY_REQUESTS,
            "{surface}: another client behind the trusted proxy has its own bucket"
        );
    }
}

/// IP limit before the captcha: once over the limit the client gets `429`,
/// not the captcha challenge error, so no captcha work is done for it.
#[actix_web::test]
async fn web_login_ip_limit_runs_before_the_captcha() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state.clone());
    state.runtime_config.apply(common::system_config_model(
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED_KEY,
        "true",
    ));
    let login = LOGIN;
    let peer = "198.51.100.190:12345";

    let (status, _, body) = send(&app, request(login, peer)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaRequired.as_str());
    let limited = send(&app, request(login, peer)).await;
    assert_web_limited(login, &limited);
}

/// IP limit before the login backoff: requests rejected by the IP limit are
/// not recorded as failures. One client fails once and then floods; the
/// backoff still needs two more real failures (from other clients) before it
/// engages, exactly as if the flood had never happened.
#[actix_web::test]
async fn web_login_ip_rejections_do_not_feed_the_backoff() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state);
    let login = LOGIN;

    // The backoff buckets a source by its IPv6 /64 while the IP limit keys
    // each address, so addresses of one /64 share a backoff bucket but each
    // get their own IP budget.
    let flooder = "[2001:db8:7:7::200]:12345";
    let (status, ..) = send(&app, request(login, flooder)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "failure 1");
    for _ in 0..5 {
        let limited = send(&app, request(login, flooder)).await;
        assert_web_limited(login, &limited);
    }

    let (status, ..) = send(&app, request(login, "[2001:db8:7:7::201]:12345")).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "failure 2: the IP-limited flood must not have counted"
    );
    let (status, ..) = send(&app, request(login, "[2001:db8:7:7::202]:12345")).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "failure 3 starts the backoff"
    );
    let backoff = send(&app, request(login, "[2001:db8:7:7::203]:12345")).await;
    assert_web_limited(login, &backoff);
    assert!(
        matches!(backoff.1, Some(1..=2)),
        "a fresh address of the /64 sees the 2s backoff, not an IP limit: {:?}",
        backoff.1
    );
}

/// On Yggdrasil `authenticate` the IP limit runs before the per-username
/// bucket and the backoff: a request it rejects consumes neither, so the
/// targeted username stays usable from other addresses.
#[actix_web::test]
async fn yggdrasil_ip_rejections_do_not_consume_the_username_bucket_or_backoff() {
    let state = setup_with_ip_limit(true, &[]).await;
    let app = create_test_app!(state);
    let flooder = "198.51.100.210:12345";

    let (status, ..) = send(
        &app,
        ygg_password_request(AUTHENTICATE, "first@example.com", flooder),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for _ in 0..5 {
        let limited = send(
            &app,
            ygg_password_request(AUTHENTICATE, "target@example.com", flooder),
        )
        .await;
        assert_yggdrasil_limited(AUTHENTICATE, &limited);
    }

    let (status, _, body) = send(
        &app,
        ygg_password_request(AUTHENTICATE, "target@example.com", "198.51.100.211:12345"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "the username bucket and backoff must be untouched by IP-limited requests: {body}"
    );
}
