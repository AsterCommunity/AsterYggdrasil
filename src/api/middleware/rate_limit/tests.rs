#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture sizes and counters are literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{IpRateLimits, rate_limit_response};
use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::config::RateLimitConfig;
use crate::runtime::test_support::memory_rate_limiter;
use actix_web::{App, HttpResponse, http::Method, test as actix_test, web};
use aster_forge_cache::{GcraFallback, GcraLimitConfig};
use aster_forge_middleware::client_ip::actix::ClientAddressMiddleware;
use aster_forge_middleware::rate_limit::actix::{
    ClientAddressKeyExtractor, RateLimit, RateLimitKeyExtractor, RateLimiterConfig,
    build_ip_rate_limit_config,
};
use aster_forge_middleware::rate_limit::{RateLimitEnforcement, RateLimitMetrics, RateLimitTier};
use aster_forge_utils::net::TrustedProxies;
use aster_forge_utils::reverse_dns::ReverseDns;
use std::num::{NonZeroU32, NonZeroU64};

const TEST_TIER: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.rate-limit.test");

fn tier(burst: u32) -> GcraLimitConfig {
    GcraLimitConfig::new(
        NonZeroU64::new(60).unwrap(),
        NonZeroU32::new(burst).unwrap(),
    )
    .unwrap()
}

/// The client-address middleware the app installs outermost; the limiters key
/// by the `ClientAddress` it stores.
fn client_address(entries: &[&str]) -> ClientAddressMiddleware {
    ClientAddressMiddleware::new(TrustedProxies::parse(entries).unwrap())
}

/// The outer client-address middleware requires a single Host on HTTP/1.1 requests.
fn request_from(method: Method, path: &str, peer: &str) -> actix_test::TestRequest {
    actix_test::TestRequest::default()
        .method(method)
        .uri(path)
        .peer_addr(peer.parse().expect("test peer address"))
        .insert_header(("Host", "localhost:8080"))
}

/// One site-shaped tier on its own memory limiter.
async fn build_rate_limit(limit: GcraLimitConfig) -> RateLimiterConfig<ClientAddressKeyExtractor> {
    build_ip_rate_limit_config(
        &memory_rate_limiter().await,
        RateLimitTier::new(
            TEST_TIER,
            limit,
            GcraFallback::Refuse,
            RateLimitMetrics::disabled(),
        ),
        rate_limit_response,
        |mut response| response.finish(),
    )
}

#[actix_web::test]
async fn limited_requests_use_the_api_response_envelope() {
    let config = build_rate_limit(tier(1)).await;
    let app = actix_test::init_service(
        App::new()
            .wrap(RateLimit::new(&config))
            .wrap(client_address(&[]))
            .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;

    let first = request_from(Method::GET, "/", "198.51.100.20:12345").to_request();
    assert_eq!(actix_test::call_service(&app, first).await.status(), 200);

    let second = request_from(Method::GET, "/", "198.51.100.20:12345").to_request();
    let response = actix_test::call_service(&app, second).await;
    assert_eq!(response.status(), 429);
    let retry_after = response
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    assert!(
        retry_after.is_some_and(|seconds| (1..=60).contains(&seconds)),
        "Retry-After must be a valid whole-second budget within the period: {retry_after:?}"
    );

    let body: serde_json::Value = actix_test::read_body_json(response).await;
    assert_eq!(body["code"], AsterErrorCode::RateLimited.as_str());
    assert_eq!(body["error"]["retryable"], true);
    assert!(body["data"].is_null());
}

#[actix_web::test]
async fn burst_window_admits_the_full_burst_then_rejects() {
    // burst=3 with a 60s period: the first three requests consume the whole
    // bucket, the fourth is rejected, and nothing before that is limited.
    let config = build_rate_limit(tier(3)).await;
    let app = actix_test::init_service(
        App::new()
            .wrap(RateLimit::new(&config))
            .wrap(client_address(&[]))
            .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;

    let request = || request_from(Method::GET, "/", "198.51.100.21:12345").to_request();
    for _ in 0..3 {
        let response = actix_test::call_service(&app, request()).await;
        assert_eq!(response.status(), 200);
        assert!(
            !response.headers().contains_key("Retry-After"),
            "admitted requests must not carry rate-limit headers"
        );
    }
    let rejected = actix_test::call_service(&app, request()).await;
    assert_eq!(rejected.status(), 429);
}

#[actix_web::test]
async fn trusted_proxy_clients_get_independent_buckets() {
    // Two clients behind one trusted proxy must not share quota state; the
    // same client from an untrusted peer keeps its own bucket.
    let config = build_rate_limit(tier(1)).await;
    let app = actix_test::init_service(
        App::new()
            .wrap(RateLimit::new(&config))
            .wrap(client_address(&["10.0.0.0/8"]))
            .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;

    let request = |peer: &str, forwarded: &str| {
        request_from(Method::GET, "/", peer)
            .insert_header(("X-Forwarded-For", forwarded))
            .to_request()
    };

    let first = actix_test::call_service(&app, request("10.0.0.5:12345", "203.0.113.10")).await;
    assert_eq!(first.status(), 200);

    let exhausted = actix_test::call_service(&app, request("10.0.0.5:54321", "203.0.113.10")).await;
    assert_eq!(exhausted.status(), 429, "same client IP shares the bucket");

    let other = actix_test::call_service(&app, request("10.0.0.5:12345", "198.51.100.2")).await;
    assert_eq!(
        other.status(),
        200,
        "a different client gets a fresh bucket"
    );

    let spoofed = actix_test::call_service(&app, request("11.0.0.1:12345", "203.0.113.10")).await;
    assert_eq!(
        spoofed.status(),
        200,
        "untrusted peers ignore forwarded IPs"
    );
}

#[actix_web::test]
async fn cloned_configs_share_quota_across_worker_apps() {
    let config = build_rate_limit(tier(1)).await;
    let worker_one = config.clone();
    let worker_two = config.clone();
    let app_one = actix_test::init_service(
        App::new()
            .wrap(RateLimit::new(&worker_one))
            .wrap(client_address(&[]))
            .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;
    let app_two = actix_test::init_service(
        App::new()
            .wrap(RateLimit::new(&worker_two))
            .wrap(client_address(&[]))
            .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;

    let first = request_from(Method::GET, "/", "198.51.100.30:12345").to_request();
    assert_eq!(
        actix_test::call_service(&app_one, first).await.status(),
        200
    );

    let second = request_from(Method::GET, "/", "198.51.100.30:12345").to_request();
    assert_eq!(
        actix_test::call_service(&app_two, second).await.status(),
        429,
        "worker apps must consume the same allowance"
    );
}

async fn limits_with(config: &RateLimitConfig) -> IpRateLimits {
    IpRateLimits::new(
        &memory_rate_limiter().await,
        config,
        &RateLimitMetrics::disabled(),
    )
    .expect("the distinct tier ids of the test config cannot collide")
}

async fn limits(enabled: bool) -> IpRateLimits {
    limits_with(&RateLimitConfig {
        enabled,
        auth: tier(1),
        yggdrasil_auth: tier(1),
        public: tier(1),
        api: tier(1),
        ..Default::default()
    })
    .await
}

fn ok() -> actix_web::Route {
    web::post().to(|| async { HttpResponse::Ok().finish() })
}

#[actix_web::test]
async fn disabled_limits_leave_every_tier_unlimited() {
    let limits = limits(false).await;
    let app = actix_test::init_service(
        App::new()
            .wrap(client_address(&[]))
            .service(web::resource("/auth").wrap(limits.auth()).route(ok()))
            .service(
                web::resource("/ygg")
                    .wrap(limits.yggdrasil_auth())
                    .route(ok()),
            )
            .service(web::resource("/public").wrap(limits.public()).route(ok()))
            .service(web::resource("/api").wrap(limits.api()).route(ok()))
            .service(
                web::resource("/ygg-api")
                    .wrap(limits.yggdrasil_api())
                    .route(ok()),
            ),
    )
    .await;
    for path in ["/auth", "/ygg", "/public", "/api", "/ygg-api"] {
        for _ in 0..3 {
            let request = request_from(Method::POST, path, "198.51.100.40:12345").to_request();
            assert_eq!(
                actix_test::call_service(&app, request).await.status(),
                200,
                "{path} must not be limited while rate_limit.enabled is off"
            );
        }
    }
}

#[actix_web::test]
async fn auth_tier_is_one_bucket_across_routes_and_separate_from_the_others() {
    // Two routes behind `auth()` share the bucket, so spreading attempts
    // across endpoints buys nothing; `yggdrasil_auth()` and `api()` keep
    // their own buckets for the same client.
    let limits = limits(true).await;
    let app = actix_test::init_service(
        App::new()
            .wrap(client_address(&[]))
            .service(web::resource("/login").wrap(limits.auth()).route(ok()))
            .service(web::resource("/register").wrap(limits.auth()).route(ok()))
            .service(
                web::resource("/ygg")
                    .wrap(limits.yggdrasil_auth())
                    .route(ok()),
            )
            .service(web::resource("/api").wrap(limits.api()).route(ok())),
    )
    .await;
    let request = |path: &str| request_from(Method::POST, path, "198.51.100.41:12345").to_request();

    assert_eq!(
        actix_test::call_service(&app, request("/login"))
            .await
            .status(),
        200
    );
    let other_route = actix_test::call_service(&app, request("/register")).await;
    assert_eq!(other_route.status(), 429, "auth routes share one bucket");
    let body: serde_json::Value = actix_test::read_body_json(other_route).await;
    assert_eq!(body["code"], AsterErrorCode::RateLimited.as_str());

    assert_eq!(
        actix_test::call_service(&app, request("/ygg"))
            .await
            .status(),
        200,
        "the Yggdrasil auth bucket is independent"
    );
    assert_eq!(
        actix_test::call_service(&app, request("/api"))
            .await
            .status(),
        200,
        "the api bucket is independent"
    );
}

#[actix_web::test]
async fn every_tier_is_its_own_bucket_with_its_own_response_shape() {
    // One client exhausts each tier in turn; the others stay open, and
    // each answers in its surface's shape.
    let limits = limits(true).await;
    let app = actix_test::init_service(
        App::new()
            .wrap(client_address(&[]))
            .service(web::resource("/auth").wrap(limits.auth()).route(ok()))
            .service(
                web::resource("/ygg-auth")
                    .wrap(limits.yggdrasil_auth())
                    .route(ok()),
            )
            .service(web::resource("/public").wrap(limits.public()).route(ok()))
            .service(web::resource("/api").wrap(limits.api()).route(ok()))
            .service(
                web::resource("/ygg-api")
                    .wrap(limits.yggdrasil_api())
                    .route(ok()),
            ),
    )
    .await;
    let request = |path: &str| request_from(Method::POST, path, "198.51.100.44:12345").to_request();
    let paths = ["/auth", "/ygg-auth", "/public", "/api", "/ygg-api"];
    for path in paths {
        assert_eq!(
            actix_test::call_service(&app, request(path)).await.status(),
            200,
            "{path}: first request of a fresh tier bucket"
        );
    }
    for path in paths {
        let limited = actix_test::call_service(&app, request(path)).await;
        assert_eq!(limited.status(), 429, "{path}");
        let body: serde_json::Value = actix_test::read_body_json(limited).await;
        if path.starts_with("/ygg") {
            assert_eq!(body["error"], "TooManyRequestsException", "{path}");
            assert!(body.get("code").is_none(), "{path}");
        } else {
            assert_eq!(body["code"], AsterErrorCode::RateLimited.as_str(), "{path}");
        }
    }
}

#[actix_web::test]
async fn tiers_read_their_own_thresholds_from_config() {
    // Each tier admits exactly its own burst; the launcher's password tier
    // reads its own thresholds, not the site sign-in's.
    let limits = limits_with(&RateLimitConfig {
        enabled: true,
        auth: tier(4),
        yggdrasil_auth: tier(5),
        public: tier(2),
        api: tier(3),
        ..Default::default()
    })
    .await;
    let app = actix_test::init_service(
        App::new()
            .wrap(client_address(&[]))
            .service(web::resource("/auth").wrap(limits.auth()).route(ok()))
            .service(
                web::resource("/ygg-auth")
                    .wrap(limits.yggdrasil_auth())
                    .route(ok()),
            )
            .service(web::resource("/public").wrap(limits.public()).route(ok()))
            .service(web::resource("/api").wrap(limits.api()).route(ok()))
            .service(
                web::resource("/ygg-api")
                    .wrap(limits.yggdrasil_api())
                    .route(ok()),
            ),
    )
    .await;
    for (path, burst) in [
        ("/auth", 4),
        ("/ygg-auth", 5),
        ("/public", 2),
        ("/api", 3),
        ("/ygg-api", 3),
    ] {
        for attempt in 1..=burst {
            let request = request_from(Method::POST, path, "198.51.100.45:12345").to_request();
            assert_eq!(
                actix_test::call_service(&app, request).await.status(),
                200,
                "{path} request {attempt}/{burst}"
            );
        }
        let request = request_from(Method::POST, path, "198.51.100.45:12345").to_request();
        assert_eq!(
            actix_test::call_service(&app, request).await.status(),
            429,
            "{path} request {}",
            burst + 1
        );
    }
}

#[test]
fn default_public_and_api_tiers_match_the_documented_values() {
    let config = RateLimitConfig::default();
    assert!(config.enabled);
    assert_eq!(
        (
            config.public.seconds_per_request().get(),
            config.public.burst_size().get()
        ),
        (1, 30)
    );
    assert_eq!(
        (
            config.api.seconds_per_request().get(),
            config.api.burst_size().get()
        ),
        (1, 120)
    );
}

#[actix_web::test]
async fn yggdrasil_auth_tier_answers_with_the_protocol_body() {
    let limits = limits(true).await;
    let app = actix_test::init_service(
        App::new().wrap(client_address(&[])).service(
            web::resource("/ygg")
                .wrap(limits.yggdrasil_auth())
                .route(ok()),
        ),
    )
    .await;
    let request = || request_from(Method::POST, "/ygg", "198.51.100.42:12345").to_request();
    assert_eq!(
        actix_test::call_service(&app, request()).await.status(),
        200
    );

    let limited = actix_test::call_service(&app, request()).await;
    assert_eq!(limited.status(), 429);
    assert!(limited.headers().contains_key("Retry-After"));
    let body: serde_json::Value = actix_test::read_body_json(limited).await;
    assert_eq!(body["error"], "TooManyRequestsException");
    assert!(
        body.get("code").is_none(),
        "no API envelope on the protocol"
    );
}

#[actix_web::test]
async fn cloned_limits_share_quota_across_worker_apps() {
    // `AppState` hands each Actix worker a clone; all of them must drain
    // the same bucket.
    let limits = limits(true).await;
    let worker_app = |limits: IpRateLimits| {
        actix_test::init_service(
            App::new()
                .wrap(client_address(&[]))
                .service(web::resource("/login").wrap(limits.auth()).route(ok())),
        )
    };
    let app_one = worker_app(limits.clone()).await;
    let app_two = worker_app(limits.clone()).await;
    let request = || request_from(Method::POST, "/login", "198.51.100.43:12345").to_request();
    assert_eq!(
        actix_test::call_service(&app_one, request()).await.status(),
        200
    );
    assert_eq!(
        actix_test::call_service(&app_two, request()).await.status(),
        429
    );
}

/// A missing client address (no `ClientAddressMiddleware` installed) is a wiring failure, and
/// its answer is Yggdrasil's JSON 500 envelope, never actix's bare text. The body is asserted
/// on the extractor directly: on the HTTP service path actix consumes the error's embedded
/// response while mapping the error to a reply, so only the status survives there (Forge's
/// own actix tests assert the status on this path for the same reason).
#[actix_web::test]
async fn a_missing_client_address_answers_the_product_error_envelope() {
    let extractor = ClientAddressKeyExtractor::new(rate_limit_response, |mut response| {
        response.json(ApiResponse::<()>::error_body(
            AsterErrorCode::InternalServerError,
            "Internal Server Error",
            None,
        ))
    });
    let request = actix_test::TestRequest::default()
        .peer_addr("198.51.100.10:12345".parse().expect("test peer address"))
        .to_srv_request();
    let error = extractor.extract_key(&request).unwrap_err();
    assert_eq!(error.as_response_error().status_code(), 500);
    let response = error.as_response_error().error_response();
    assert_eq!(response.status(), 500);
    let bytes = actix_web::body::to_bytes(response.into_body())
        .await
        .unwrap_or_default();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        body["code"],
        AsterErrorCode::InternalServerError.as_str(),
        "{body}"
    );
}

/// The same wiring failure on the HTTP service path still answers the envelope's 500 status.
#[actix_web::test]
async fn a_missing_client_address_answers_500_on_the_service_path() {
    let config = build_rate_limit(tier(1)).await;
    let app = actix_test::init_service(
        App::new()
            // No ClientAddressMiddleware: the extractor finds no ClientAddress.
            .wrap(RateLimit::new(&config))
            .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;
    let refused = actix_test::try_call_service(
        &app,
        request_from(Method::GET, "/", "198.51.100.10:12345").to_request(),
    )
    .await
    .expect_err("a request without a client address is refused");
    assert_eq!(refused.as_response_error().status_code(), 500);
}

/// A disabled tier extracts no key and passes every request even without a client address.
#[actix_web::test]
async fn a_disabled_tier_passes_without_a_client_address() {
    let limits = limits(false).await;
    let app = actix_test::init_service(
        App::new()
            // No ClientAddressMiddleware here either.
            .service(web::resource("/auth").wrap(limits.auth()).route(ok())),
    )
    .await;
    for _ in 0..5 {
        let response = actix_test::call_service(
            &app,
            request_from(Method::POST, "/auth", "198.51.100.10:12345").to_request(),
        )
        .await;
        assert_eq!(response.status(), 200);
    }
}

/// Building the same tier id twice refuses the set: two tiers of one id would share buckets
/// on a shared cache.
#[actix_web::test]
async fn a_repeated_tier_id_is_a_configuration_error() {
    use aster_forge_middleware::rate_limit::RateLimitTier;
    use aster_forge_middleware::rate_limit::actix::RateLimits;

    let mut limits = RateLimits::new(&memory_rate_limiter().await);
    let tier_config = RateLimitTier::new(
        TEST_TIER,
        tier(1),
        GcraFallback::Local,
        RateLimitMetrics::disabled(),
    );
    limits
        .add(
            tier_config,
            RateLimitEnforcement::Enforced,
            ClientAddressKeyExtractor::new(rate_limit_response, |mut response| response.finish()),
        )
        .expect("the first tier of its id enters the set");
    let error = limits
        .add(
            RateLimitTier::new(TEST_TIER, tier(2), GcraFallback::Local, {
                RateLimitMetrics::disabled()
            }),
            RateLimitEnforcement::Enforced,
            ClientAddressKeyExtractor::new(rate_limit_response, |mut response| response.finish()),
        )
        .err()
        .expect("the second tier of the id is refused");
    assert!(
        error.to_string().contains(TEST_TIER.as_str()),
        "the error names the duplicated id: {error}"
    );
}
