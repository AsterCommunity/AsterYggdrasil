//! Product boundary for API rate limiting.
//!
//! Forge owns the trusted-proxy-aware IP extraction mechanics and the Actix
//! middleware that wraps the `governor` crate directly (GPL-free since
//! `aster_forge_middleware` 0.1.0-alpha.6). This module keeps Yggdrasil's
//! response bodies for `429 Too Many Requests` and maps deployment config into
//! the shared limiters.
//!
//! [`IpRateLimits`] is built once per process (it lives in `AppState`) and
//! handed to route registration, so every Actix worker wraps the same quota
//! state: a per-worker limiter would multiply the effective limit by the
//! worker count and make it depend on which worker accepted the connection.

use actix_web::middleware::Condition;
use actix_web::{HttpResponse, HttpResponseBuilder};

use aster_forge_middleware::actix::rate_limit::{
    RateLimit, RateLimiterConfig, TrustedProxyIpKeyExtractor,
    build_ip_rate_limit_config_with_rejection_response,
};

use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::config::{RateLimitConfig, RateLimitTier};

/// The per-request middleware an [`IpRateLimits`] tier installs; a no-op
/// when `rate_limit.enabled` is off.
pub type IpRateLimitMiddleware = Condition<RateLimit<TrustedProxyIpKeyExtractor>>;

/// Process-wide per-IP limiters, keyed by the trusted-proxy-aware client IP.
///
/// Each tier is one bucket per client IP shared by every route it wraps, so a
/// client cannot multiply its budget by spreading attempts across endpoints:
///
/// - [`Self::auth`]: the site's credential and auth-flow endpoints, answered
///   with the API envelope (`rate_limited`).
/// - [`Self::yggdrasil_auth`]: the Yggdrasil endpoints that take a password
///   (`authenticate`, `signout`), answered with the protocol body
///   (`TooManyRequestsException`). Same `rate_limit.auth` thresholds, separate
///   bucket: the response shapes differ, and a player signing in to the site
///   and the launcher from one address should not split one budget.
/// - [`Self::write`]: the administrator API.
#[derive(Clone)]
pub struct IpRateLimits {
    enabled: bool,
    auth: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    yggdrasil_auth: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    write: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
}

impl IpRateLimits {
    /// Builds every tier from the static rate-limit config and the trusted
    /// proxy list (the same client-IP resolution for all tiers).
    pub fn from_config(rate_limit: &RateLimitConfig, trusted_proxies: &[String]) -> Self {
        Self {
            enabled: rate_limit.enabled,
            auth: build_rate_limit(&rate_limit.auth, trusted_proxies, rate_limit_response),
            yggdrasil_auth: build_rate_limit(
                &rate_limit.auth,
                trusted_proxies,
                crate::api::middleware::yggdrasil_rate_limit::ip_rate_limit_response,
            ),
            write: build_rate_limit(&rate_limit.write, trusted_proxies, rate_limit_response),
        }
    }

    /// Middleware for the site's credential and auth-flow endpoints.
    pub fn auth(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.auth)
    }

    /// Middleware for the password-taking Yggdrasil `authserver` endpoints.
    pub fn yggdrasil_auth(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.yggdrasil_auth)
    }

    /// Middleware for the administrator API.
    pub fn write(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.write)
    }

    fn middleware(
        &self,
        config: &RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    ) -> IpRateLimitMiddleware {
        Condition::new(self.enabled, RateLimit::new(config))
    }
}

fn build_rate_limit<F>(
    tier: &RateLimitTier,
    trusted_proxies: &[String],
    rejection_response: F,
) -> RateLimiterConfig<TrustedProxyIpKeyExtractor>
where
    F: Fn(u64, HttpResponseBuilder) -> HttpResponse + Send + Sync + 'static,
{
    build_ip_rate_limit_config_with_rejection_response(
        tier.seconds_per_request,
        tier.burst_size,
        trusted_proxies,
        rejection_response,
    )
}

fn rate_limit_response(wait_time: u64, mut response: HttpResponseBuilder) -> HttpResponse {
    // Forge already set Retry-After; keep the envelope fields product-owned.
    response.json(rate_limited_body(wait_time))
}

/// A `429` in the same shape as the IP limiter's rejection, for admission
/// checks enforced inside handlers (the per-account login backoff), so a
/// client cannot tell which limit it hit.
pub fn too_many_requests_response(wait_time: u64) -> HttpResponse {
    HttpResponse::TooManyRequests()
        .insert_header(("Retry-After", wait_time.to_string()))
        .json(rate_limited_body(wait_time))
}

fn rate_limited_body(wait_time: u64) -> ApiResponse<()> {
    ApiResponse::<()>::error_body(
        AsterErrorCode::RateLimited,
        format!("Too Many Requests, retry after {wait_time}s"),
        Some(true),
    )
}

#[cfg(test)]
mod tests {
    use super::{IpRateLimits, build_rate_limit, rate_limit_response};
    use crate::api::error_code::AsterErrorCode;
    use crate::config::{RateLimitConfig, RateLimitTier};
    use actix_web::{App, HttpResponse, test as actix_test, web};
    use aster_forge_middleware::actix::rate_limit::RateLimit;
    use std::num::{NonZeroU32, NonZeroU64};

    fn tier(burst: u32) -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: NonZeroU64::new(60).unwrap(),
            burst_size: NonZeroU32::new(burst).unwrap(),
        }
    }

    #[actix_web::test]
    async fn limited_requests_use_the_api_response_envelope() {
        let config = build_rate_limit(&tier(1), &[], rate_limit_response);
        let app = actix_test::init_service(
            App::new()
                .wrap(RateLimit::new(&config))
                .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
        )
        .await;

        let first = actix_test::TestRequest::get()
            .uri("/")
            .peer_addr("198.51.100.20:12345".parse().unwrap())
            .to_request();
        assert_eq!(actix_test::call_service(&app, first).await.status(), 200);

        let second = actix_test::TestRequest::get()
            .uri("/")
            .peer_addr("198.51.100.20:12345".parse().unwrap())
            .to_request();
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
        let config = build_rate_limit(&tier(3), &[], rate_limit_response);
        let app = actix_test::init_service(
            App::new()
                .wrap(RateLimit::new(&config))
                .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
        )
        .await;

        let request = || {
            actix_test::TestRequest::get()
                .uri("/")
                .peer_addr("198.51.100.21:12345".parse().unwrap())
                .to_request()
        };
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
    async fn missing_peer_addr_shares_one_loopback_bucket() {
        // UDS-style deployments have no peer address; every request then shares
        // the loopback bucket regardless of the (spoofable) forwarded chain.
        let config = build_rate_limit(&tier(1), &["10.0.0.0/8".to_string()], rate_limit_response);
        let app = actix_test::init_service(
            App::new()
                .wrap(RateLimit::new(&config))
                .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
        )
        .await;

        let forwarded = actix_test::TestRequest::get()
            .uri("/")
            .insert_header(("X-Forwarded-For", "203.0.113.10"))
            .to_request();
        assert_eq!(
            actix_test::call_service(&app, forwarded).await.status(),
            200
        );

        let other_forwarded = actix_test::TestRequest::get()
            .uri("/")
            .insert_header(("X-Forwarded-For", "198.51.100.2"))
            .to_request();
        let response = actix_test::call_service(&app, other_forwarded).await;
        assert_eq!(
            response.status(),
            429,
            "a different forwarded IP must not open a second bucket without a peer address"
        );
    }

    #[actix_web::test]
    async fn trusted_proxy_clients_get_independent_buckets() {
        // Two clients behind one trusted proxy must not share quota state; the
        // same client from an untrusted peer keeps its own bucket.
        let config = build_rate_limit(&tier(1), &["10.0.0.0/8".to_string()], rate_limit_response);
        let app = actix_test::init_service(
            App::new()
                .wrap(RateLimit::new(&config))
                .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
        )
        .await;

        let request = |peer: &str, forwarded: &str| {
            actix_test::TestRequest::get()
                .uri("/")
                .peer_addr(peer.parse().unwrap())
                .insert_header(("X-Forwarded-For", forwarded))
                .to_request()
        };

        let first = actix_test::call_service(&app, request("10.0.0.5:12345", "203.0.113.10")).await;
        assert_eq!(first.status(), 200);

        let exhausted =
            actix_test::call_service(&app, request("10.0.0.5:54321", "203.0.113.10")).await;
        assert_eq!(exhausted.status(), 429, "same client IP shares the bucket");

        let other = actix_test::call_service(&app, request("10.0.0.5:12345", "198.51.100.2")).await;
        assert_eq!(
            other.status(),
            200,
            "a different client gets a fresh bucket"
        );

        let spoofed =
            actix_test::call_service(&app, request("11.0.0.1:12345", "203.0.113.10")).await;
        assert_eq!(
            spoofed.status(),
            200,
            "untrusted peers ignore forwarded IPs"
        );
    }

    #[actix_web::test]
    async fn cloned_configs_share_quota_across_worker_apps() {
        let config = build_rate_limit(&tier(1), &[], rate_limit_response);
        let worker_one = config.clone();
        let worker_two = config.clone();
        let app_one = actix_test::init_service(
            App::new()
                .wrap(RateLimit::new(&worker_one))
                .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
        )
        .await;
        let app_two = actix_test::init_service(
            App::new()
                .wrap(RateLimit::new(&worker_two))
                .route("/", web::get().to(|| async { HttpResponse::Ok().finish() })),
        )
        .await;

        let first = actix_test::TestRequest::get()
            .uri("/")
            .peer_addr("198.51.100.30:12345".parse().unwrap())
            .to_request();
        assert_eq!(
            actix_test::call_service(&app_one, first).await.status(),
            200
        );

        let second = actix_test::TestRequest::get()
            .uri("/")
            .peer_addr("198.51.100.30:12345".parse().unwrap())
            .to_request();
        assert_eq!(
            actix_test::call_service(&app_two, second).await.status(),
            429,
            "worker apps must consume the same allowance"
        );
    }

    fn limits(enabled: bool, trusted_proxies: &[String]) -> IpRateLimits {
        IpRateLimits::from_config(
            &RateLimitConfig {
                enabled,
                auth: tier(1),
                write: tier(1),
                ..Default::default()
            },
            trusted_proxies,
        )
    }

    fn ok() -> actix_web::Route {
        web::post().to(|| async { HttpResponse::Ok().finish() })
    }

    #[actix_web::test]
    async fn disabled_limits_leave_every_tier_unlimited() {
        let limits = limits(false, &[]);
        let app = actix_test::init_service(
            App::new()
                .service(web::resource("/auth").wrap(limits.auth()).route(ok()))
                .service(
                    web::resource("/ygg")
                        .wrap(limits.yggdrasil_auth())
                        .route(ok()),
                )
                .service(web::resource("/admin").wrap(limits.write()).route(ok())),
        )
        .await;
        for path in ["/auth", "/ygg", "/admin"] {
            for _ in 0..3 {
                let request = actix_test::TestRequest::post()
                    .uri(path)
                    .peer_addr("198.51.100.40:12345".parse().unwrap())
                    .to_request();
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
        // across endpoints buys nothing; `yggdrasil_auth()` and `write()` keep
        // their own buckets for the same client.
        let limits = limits(true, &[]);
        let app = actix_test::init_service(
            App::new()
                .service(web::resource("/login").wrap(limits.auth()).route(ok()))
                .service(web::resource("/register").wrap(limits.auth()).route(ok()))
                .service(
                    web::resource("/ygg")
                        .wrap(limits.yggdrasil_auth())
                        .route(ok()),
                )
                .service(web::resource("/admin").wrap(limits.write()).route(ok())),
        )
        .await;
        let request = |path: &str| {
            actix_test::TestRequest::post()
                .uri(path)
                .peer_addr("198.51.100.41:12345".parse().unwrap())
                .to_request()
        };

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
            actix_test::call_service(&app, request("/admin"))
                .await
                .status(),
            200,
            "the write bucket is independent"
        );
    }

    #[actix_web::test]
    async fn yggdrasil_auth_tier_answers_with_the_protocol_body() {
        let limits = limits(true, &[]);
        let app = actix_test::init_service(
            App::new().service(
                web::resource("/ygg")
                    .wrap(limits.yggdrasil_auth())
                    .route(ok()),
            ),
        )
        .await;
        let request = || {
            actix_test::TestRequest::post()
                .uri("/ygg")
                .peer_addr("198.51.100.42:12345".parse().unwrap())
                .to_request()
        };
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
        let limits = limits(true, &[]);
        let worker_app = |limits: IpRateLimits| {
            actix_test::init_service(
                App::new().service(web::resource("/login").wrap(limits.auth()).route(ok())),
            )
        };
        let app_one = worker_app(limits.clone()).await;
        let app_two = worker_app(limits.clone()).await;
        let request = || {
            actix_test::TestRequest::post()
                .uri("/login")
                .peer_addr("198.51.100.43:12345".parse().unwrap())
                .to_request()
        };
        assert_eq!(
            actix_test::call_service(&app_one, request()).await.status(),
            200
        );
        assert_eq!(
            actix_test::call_service(&app_two, request()).await.status(),
            429
        );
    }

    #[test]
    fn rejection_response_maps_the_api_envelope_without_touching_retry_after() {
        // Forge's middleware inserts Retry-After before invoking the factory.
        let mut builder =
            actix_web::HttpResponse::build(actix_web::http::StatusCode::TOO_MANY_REQUESTS);
        builder.insert_header(("Retry-After", "7"));
        let response = rate_limit_response(7, builder);
        assert_eq!(
            response.headers().get("Retry-After").unwrap(),
            "7",
            "the middleware-provided Retry-After survives the factory"
        );
        assert_eq!(
            response.status(),
            actix_web::http::StatusCode::TOO_MANY_REQUESTS
        );
    }
}
