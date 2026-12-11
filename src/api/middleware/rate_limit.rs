//! Product boundary for API rate limiting.
//!
//! Forge owns the trusted-proxy-aware IP extraction, the GCRA limiter and the
//! Actix middleware. This module names Yggdrasil's tiers (each with its own
//! reverse-DNS id and outage fallback), keeps Yggdrasil's response bodies for
//! `429 Too Many Requests`, and builds the process's one [`GcraLimiter`].
//!
//! [`IpRateLimits`] is built once per process (it lives in `AppState`) and
//! handed to route registration, so every Actix worker wraps the same quota
//! state. On a Redis cache every tier enforces one limit across all instances;
//! on the memory cache (or a Redis configuration that fell back to memory at
//! startup) each instance keeps its own buckets.

use std::sync::Arc;

use actix_web::middleware::Condition;
use actix_web::{HttpResponse, HttpResponseBuilder};
use aster_forge_cache::{CacheBackend, GcraFallback, GcraLimiter};
use aster_forge_metrics::SharedMetricsRecorder;
use aster_forge_middleware::rate_limit::actix::{
    RateLimit, RateLimiterConfig, TrustedProxyIpKeyExtractor,
    build_ip_rate_limit_config_with_rejection_response,
};
use aster_forge_middleware::rate_limit::{
    RateLimitClientMetrics, RateLimitMetrics, RateLimitRejection, RateLimitTier,
};
use aster_forge_utils::net::TrustedProxies;
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_forge_utils::time::TimeSource;

use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::config::RateLimitConfig;
use crate::errors::{AsterError, Result};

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
/// Every tier, the credential tiers (`auth`, `yggdrasil_auth`) included, falls
/// back to per-instance buckets while a shared Redis store is unavailable.
/// For the credential tiers this is an accepted trade-off (decided by the
/// maintainer, 2026-12-12): a Redis outage is rare and staying available comes
/// first, so for its duration the limit applies per instance rather than
/// cluster-wide instead of refusing every sign-in.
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
    /// Builds every tier on the process's `limiter` from the static
    /// rate-limit config and the trusted proxy list (the same client-IP
    /// resolution for all tiers). Limits were validated when the
    /// configuration loaded, so this cannot fail.
    pub fn new(
        limiter: &GcraLimiter,
        rate_limit: &RateLimitConfig,
        trusted_proxies: &TrustedProxies,
        metrics: &RateLimitMetrics,
    ) -> Self {
        let site = |id, limit, fallback| {
            build_ip_rate_limit_config_with_rejection_response(
                limiter,
                RateLimitTier::new(id, limit, fallback, metrics.clone()),
                trusted_proxies.clone(),
                rate_limit_response,
            )
        };
        let protocol = |id, limit, fallback| {
            build_ip_rate_limit_config_with_rejection_response(
                limiter,
                RateLimitTier::new(id, limit, fallback, metrics.clone()),
                trusted_proxies.clone(),
                crate::api::middleware::yggdrasil_rate_limit::ip_rate_limit_response,
            )
        };
        Self {
            enabled: rate_limit.enabled,
            auth: site(AUTH_TIER, rate_limit.auth, GcraFallback::Local),
            yggdrasil_auth: protocol(YGGDRASIL_AUTH_TIER, rate_limit.auth, GcraFallback::Local),
            public: site(PUBLIC_TIER, rate_limit.public, GcraFallback::Local),
            api: site(API_TIER, rate_limit.api, GcraFallback::Local),
            yggdrasil_api: protocol(YGGDRASIL_API_TIER, rate_limit.api, GcraFallback::Local),
            write: site(WRITE_TIER, rate_limit.write, GcraFallback::Local),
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

/// Builds the process's one limiter on `cache`, running its GCRA startup
/// checks once: on Redis, the server version and the eviction setting
/// `rate_limit.redis_eviction` accepts. The checks run even with
/// `rate_limit.enabled = false`, because the cache is shared.
///
/// # Errors
///
/// A configuration error when a check fails: the server refuses to start.
pub async fn start_rate_limiter(
    cache: Arc<dyn CacheBackend>,
    rate_limit: &RateLimitConfig,
    time_source: Arc<dyn TimeSource>,
) -> Result<GcraLimiter> {
    let limiter = GcraLimiter::new(cache, rate_limit.redis_eviction, time_source)
        .await
        .map_err(|error| {
            AsterError::config_error(format!(
                "the shared rate limiter cannot start (its checks run even with \
                 [rate_limit] enabled = false): {error}"
            ))
        })?;
    tracing::info!(
        scope = limiter.scope().as_str(),
        backend = limiter.backend_name(),
        "rate limiting started"
    );
    Ok(limiter)
}

/// The rate-limit decision metrics on `recorder`'s provider, or none without
/// one.
///
/// # Errors
///
/// The provider refused the instruments (registered twice).
pub fn rate_limit_metrics(recorder: &SharedMetricsRecorder) -> Result<RateLimitMetrics> {
    Ok(match recorder.provider() {
        Some(provider) => RateLimitMetrics::new(Arc::new(
            RateLimitClientMetrics::new(&provider)
                .map_err(|error| AsterError::config_error(error.to_string()))?,
        )),
        None => RateLimitMetrics::disabled(),
    })
}

fn rate_limit_response(
    rejection: RateLimitRejection,
    mut response: HttpResponseBuilder,
) -> HttpResponse {
    // Forge already set Retry-After; keep the envelope fields product-owned.
    response.json(rate_limited_body(rejection.retry_after_seconds()))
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
mod tests;
