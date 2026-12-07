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

use aster_forge_cache::{GcraFallback, GcraLimiter};
use aster_forge_middleware::actix::rate_limit::{
    RateLimit, RateLimitTier as ForgeRateLimitTier, RateLimiterConfig, TrustedProxyIpKeyExtractor,
    build_ip_rate_limit_config_with_rejection_response,
};
use aster_forge_middleware::shared::rate_limit::RateLimitMetrics;
use aster_forge_utils::net::TrustedProxies;
use aster_forge_utils::reverse_dns::ReverseDns;

use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::config::{RateLimitConfig, RateLimitTier};
use crate::errors::{AsterError, Result};

/// Tier ids of the per-IP limiters, one bucket family each. On a shared cache
/// the id prefixes the Redis key, so it is part of the deployment's state.
const AUTH_TIER: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.rate-limit.auth");
const YGGDRASIL_AUTH_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.yggdrasil-auth");
const PUBLIC_TIER: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.rate-limit.public");
const API_TIER: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.rate-limit.api");
const YGGDRASIL_API_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.yggdrasil-api");
const WRITE_TIER: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.rate-limit.write");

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
/// - [`Self::public`]: anonymous site reads (texture library browsing,
///   bootstrap reads such as the frontend config, session check, captcha and
///   external-auth provider discovery).
/// - [`Self::api`]: the session-authenticated site API outside the admin
///   scope (account, profiles, wardrobe, profile and session management,
///   library copy and report).
/// - [`Self::yggdrasil_api`]: the token-authenticated Yggdrasil texture
///   upload and delete, answered with the protocol body. Same `rate_limit.api`
///   thresholds, separate bucket, for the same reason as `yggdrasil_auth`.
/// - [`Self::write`]: the administrator API.
///
/// Every route carries at most one tier. Launcher and game-server protocol
/// traffic (session join/hasJoined, profile lookups, token refresh and
/// validation, texture bytes) carries none; see `routes::yggdrasil`.
#[derive(Clone)]
pub struct IpRateLimits {
    enabled: bool,
    auth: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    yggdrasil_auth: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    public: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    api: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    yggdrasil_api: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
    write: RateLimiterConfig<TrustedProxyIpKeyExtractor>,
}

impl IpRateLimits {
    /// Builds every tier from the static rate-limit config and the trusted
    /// proxy list (the same client-IP resolution for all tiers) on the
    /// process's one GCRA limiter: deployment-wide on a Redis cache,
    /// in-process on the memory cache.
    ///
    /// The credential tiers refuse while a shared store is unavailable; the
    /// others fall back to this instance's own buckets.
    ///
    /// # Errors
    /// A configuration error when a tier's span exceeds the shared limit.
    pub fn from_config(
        rate_limit: &RateLimitConfig,
        trusted_proxies: &TrustedProxies,
        limiter: &GcraLimiter,
    ) -> Result<Self> {
        let ip_tier = |id, tier: &RateLimitTier, fallback, response: RejectionResponse| {
            Ok::<_, AsterError>(build_ip_rate_limit_config_with_rejection_response(
                limiter,
                forge_tier(id, tier, fallback)?,
                trusted_proxies.clone(),
                response,
            ))
        };
        let ygg_response = crate::api::middleware::yggdrasil_rate_limit::ip_rate_limit_response;
        Ok(Self {
            enabled: rate_limit.enabled,
            auth: ip_tier(
                AUTH_TIER,
                &rate_limit.auth,
                GcraFallback::Refuse,
                rate_limit_response,
            )?,
            yggdrasil_auth: ip_tier(
                YGGDRASIL_AUTH_TIER,
                &rate_limit.auth,
                GcraFallback::Refuse,
                ygg_response,
            )?,
            public: ip_tier(
                PUBLIC_TIER,
                &rate_limit.public,
                GcraFallback::Local,
                rate_limit_response,
            )?,
            api: ip_tier(
                API_TIER,
                &rate_limit.api,
                GcraFallback::Local,
                rate_limit_response,
            )?,
            yggdrasil_api: ip_tier(
                YGGDRASIL_API_TIER,
                &rate_limit.api,
                GcraFallback::Local,
                ygg_response,
            )?,
            write: ip_tier(
                WRITE_TIER,
                &rate_limit.write,
                GcraFallback::Local,
                rate_limit_response,
            )?,
        })
    }

    /// Middleware for the site's credential and auth-flow endpoints.
    pub fn auth(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.auth)
    }

    /// Middleware for the password-taking Yggdrasil `authserver` endpoints.
    pub fn yggdrasil_auth(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.yggdrasil_auth)
    }

    /// Middleware for anonymous site reads.
    pub fn public(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.public)
    }

    /// Middleware for the session-authenticated site API outside `/admin`.
    pub fn api(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.api)
    }

    /// Middleware for the token-authenticated Yggdrasil texture upload and
    /// delete endpoints.
    pub fn yggdrasil_api(&self) -> IpRateLimitMiddleware {
        self.middleware(&self.yggdrasil_api)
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

type RejectionResponse = fn(u64, HttpResponseBuilder) -> HttpResponse;

/// One Forge tier from a product tier: its reverse-DNS id, limit and outage fallback.
pub(crate) fn forge_tier(
    id: ReverseDns,
    tier: &RateLimitTier,
    fallback: GcraFallback,
) -> Result<ForgeRateLimitTier> {
    let limit = tier.gcra_limit().map_err(|error| {
        AsterError::config_error(format!("rate limit tier {}: {error}", id.as_str()))
    })?;
    Ok(ForgeRateLimitTier::new(
        id,
        limit,
        fallback,
        RateLimitMetrics::disabled(),
    ))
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
    use super::{IpRateLimits, forge_tier, rate_limit_response};
    use crate::api::error_code::AsterErrorCode;
    use crate::config::{RateLimitConfig, RateLimitTier};
    use actix_web::{App, HttpResponse, test as actix_test, web};
    use aster_forge_cache::GcraFallback;
    use aster_forge_middleware::actix::rate_limit::RateLimit;
    use aster_forge_middleware::actix::rate_limit::{
        RateLimiterConfig, TrustedProxyIpKeyExtractor,
        build_ip_rate_limit_config_with_rejection_response,
    };
    use aster_forge_utils::net::TrustedProxies;
    use aster_forge_utils::reverse_dns::ReverseDns;
    use std::num::{NonZeroU32, NonZeroU64};

    /// One tier on a fresh in-process limiter, as `IpRateLimits` builds it.
    async fn build_rate_limit(
        tier: &RateLimitTier,
        trusted_proxies: &[&str],
    ) -> RateLimiterConfig<TrustedProxyIpKeyExtractor> {
        build_ip_rate_limit_config_with_rejection_response(
            &crate::runtime::test_support::memory_rate_limiter().await,
            forge_tier(
                ReverseDns::new("com.astercosm.yggdrasil.rate-limit.test"),
                tier,
                GcraFallback::Local,
            )
            .unwrap(),
            TrustedProxies::parse(trusted_proxies).unwrap(),
            rate_limit_response,
        )
    }

    fn tier(burst: u32) -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: NonZeroU64::new(60).unwrap(),
            burst_size: NonZeroU32::new(burst).unwrap(),
        }
    }

    #[actix_web::test]
    async fn limited_requests_use_the_api_response_envelope() {
        let config = build_rate_limit(&tier(1), &[]).await;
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
        let config = build_rate_limit(&tier(3), &[]).await;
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
        let config = build_rate_limit(&tier(1), &["10.0.0.0/8"]).await;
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
        let config = build_rate_limit(&tier(1), &["10.0.0.0/8"]).await;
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
        let config = build_rate_limit(&tier(1), &[]).await;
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

    async fn limits(enabled: bool, trusted_proxies: &[&str]) -> IpRateLimits {
        IpRateLimits::from_config(
            &RateLimitConfig {
                enabled,
                auth: tier(1),
                public: tier(1),
                api: tier(1),
                write: tier(1),
                ..Default::default()
            },
            &TrustedProxies::parse(trusted_proxies).unwrap(),
            &crate::runtime::test_support::memory_rate_limiter().await,
        )
        .unwrap()
    }

    fn ok() -> actix_web::Route {
        web::post().to(|| async { HttpResponse::Ok().finish() })
    }

    #[actix_web::test]
    async fn disabled_limits_leave_every_tier_unlimited() {
        let limits = limits(false, &[]).await;
        let app = actix_test::init_service(
            App::new()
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
                )
                .service(web::resource("/admin").wrap(limits.write()).route(ok())),
        )
        .await;
        for path in ["/auth", "/ygg", "/public", "/api", "/ygg-api", "/admin"] {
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
        let limits = limits(true, &[]).await;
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
    async fn every_tier_is_its_own_bucket_with_its_own_response_shape() {
        // One client exhausts each tier in turn; the others stay open, and
        // each answers in its surface's shape.
        let limits = limits(true, &[]).await;
        let app = actix_test::init_service(
            App::new()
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
                )
                .service(web::resource("/admin").wrap(limits.write()).route(ok())),
        )
        .await;
        let request = |path: &str| {
            actix_test::TestRequest::post()
                .uri(path)
                .peer_addr("198.51.100.44:12345".parse().unwrap())
                .to_request()
        };
        let paths = [
            "/auth",
            "/ygg-auth",
            "/public",
            "/api",
            "/ygg-api",
            "/admin",
        ];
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
        // public burst 2, api burst 3: each admits exactly its own burst.
        let limits = IpRateLimits::from_config(
            &RateLimitConfig {
                enabled: true,
                public: tier(2),
                api: tier(3),
                ..Default::default()
            },
            &TrustedProxies::default(),
            &crate::runtime::test_support::memory_rate_limiter().await,
        )
        .unwrap();
        let app = actix_test::init_service(
            App::new()
                .service(web::resource("/public").wrap(limits.public()).route(ok()))
                .service(web::resource("/api").wrap(limits.api()).route(ok()))
                .service(
                    web::resource("/ygg-api")
                        .wrap(limits.yggdrasil_api())
                        .route(ok()),
                ),
        )
        .await;
        for (path, burst) in [("/public", 2), ("/api", 3), ("/ygg-api", 3)] {
            for attempt in 1..=burst {
                let request = actix_test::TestRequest::post()
                    .uri(path)
                    .peer_addr("198.51.100.45:12345".parse().unwrap())
                    .to_request();
                assert_eq!(
                    actix_test::call_service(&app, request).await.status(),
                    200,
                    "{path} request {attempt}/{burst}"
                );
            }
            let request = actix_test::TestRequest::post()
                .uri(path)
                .peer_addr("198.51.100.45:12345".parse().unwrap())
                .to_request();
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
                config.public.seconds_per_request.get(),
                config.public.burst_size.get()
            ),
            (1, 30)
        );
        assert_eq!(
            (
                config.api.seconds_per_request.get(),
                config.api.burst_size.get()
            ),
            (1, 120)
        );
    }

    #[actix_web::test]
    async fn yggdrasil_auth_tier_answers_with_the_protocol_body() {
        let limits = limits(true, &[]).await;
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
        let limits = limits(true, &[]).await;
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
