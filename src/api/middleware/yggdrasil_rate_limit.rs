//! Yggdrasil protocol rate limiting helpers.

use crate::config::RateLimitConfig;
use aster_forge_cache::{GcraFallback, GcraLimiter};
use aster_forge_middleware::rate_limit::{
    NormalizedStringRateLimiter, RateLimitEnforcement, RateLimitMetrics, RateLimitRejection,
    RateLimitTier,
};
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_yggdrasil_protocol::YggdrasilErrorBody;
use std::sync::Arc;

const AUTHENTICATE_TIER: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.rate-limit.authenticate");
const SIGNOUT_TIER: ReverseDns = ReverseDns::new("com.astercosm.yggdrasil.rate-limit.signout");

/// Per-username rate limiter for Yggdrasil protocol endpoints that accept a
/// plain-text account identifier.
///
/// Keeps separate buckets for authenticate and signout so one exhausted flow
/// cannot lock the other out; usernames are normalized before bucketing so
/// case and whitespace variants share a quota. While a shared Redis store is
/// unavailable both fall back to per-instance buckets. That is an accepted
/// trade-off for these credential buckets (decided by the maintainer,
/// 2026-12-12): a Redis outage is rare and staying available comes first, so
/// for its duration the limit applies per instance instead of refusing every
/// sign-in.
#[derive(Clone)]
pub struct YggdrasilRateLimiter {
    authenticate: Arc<NormalizedStringRateLimiter>,
    signout: Arc<NormalizedStringRateLimiter>,
}

impl YggdrasilRateLimiter {
    /// Builds both bucket families on the process's `limiter` with the
    /// `rate_limit.auth` thresholds; when the feature is disabled every check
    /// passes.
    pub fn new(
        limiter: &GcraLimiter,
        config: &RateLimitConfig,
        metrics: &RateLimitMetrics,
    ) -> Self {
        let enforcement = if config.enabled {
            RateLimitEnforcement::Enforced
        } else {
            RateLimitEnforcement::Disabled
        };
        let keyed = |id| {
            Arc::new(NormalizedStringRateLimiter::new(
                enforcement,
                limiter,
                RateLimitTier::new(id, config.auth, GcraFallback::Local, metrics.clone()),
            ))
        };
        Self {
            authenticate: keyed(AUTHENTICATE_TIER),
            signout: keyed(SIGNOUT_TIER),
        }
    }

    /// Consumes one authenticate slot for the given username, returning a
    /// rejection when the bucket is exhausted or no decision was possible.
    pub async fn check_authenticate(&self, username: &str) -> Option<YggdrasilRateLimitRejection> {
        Self::check(&self.authenticate, username).await
    }

    /// Consumes one signout slot for the given username, returning a
    /// rejection when the bucket is exhausted or no decision was possible.
    pub async fn check_signout(&self, username: &str) -> Option<YggdrasilRateLimitRejection> {
        Self::check(&self.signout, username).await
    }

    async fn check(
        limiter: &NormalizedStringRateLimiter,
        username: &str,
    ) -> Option<YggdrasilRateLimitRejection> {
        limiter
            .check(username)
            .await
            .map(|inner| YggdrasilRateLimitRejection { inner })
    }
}

/// A rejected Yggdrasil protocol request; carries the wait time and renders
/// the protocol error body.
pub struct YggdrasilRateLimitRejection {
    inner: RateLimitRejection,
}

impl YggdrasilRateLimitRejection {
    /// Whole seconds the client should wait before retrying.
    pub const fn retry_after_seconds(&self) -> u64 {
        self.inner.retry_after_seconds()
    }

    /// Builds the `429` protocol response with a `Retry-After` header and the
    /// Yggdrasil error body.
    pub fn into_response(self) -> actix_web::HttpResponse {
        too_many_requests_response(self.retry_after_seconds())
    }
}

/// The Yggdrasil `429` (`TooManyRequestsException` + `Retry-After`), shared
/// by the per-IP limiter, the per-username token bucket and the per-account
/// failure backoff so a launcher sees one shape for all of them.
pub fn too_many_requests_response(retry_after_seconds: u64) -> actix_web::HttpResponse {
    actix_web::HttpResponse::TooManyRequests()
        .insert_header(("Retry-After", retry_after_seconds.to_string()))
        .json(too_many_requests_body(retry_after_seconds))
}

/// Rejection factory for the per-IP limiter on Yggdrasil endpoints; Forge has
/// already set the status and `Retry-After` on the builder.
pub fn ip_rate_limit_response(
    rejection: RateLimitRejection,
    mut response: actix_web::HttpResponseBuilder,
) -> actix_web::HttpResponse {
    response.json(too_many_requests_body(rejection.retry_after_seconds()))
}

fn too_many_requests_body(retry_after_seconds: u64) -> YggdrasilErrorBody {
    YggdrasilErrorBody {
        error: "TooManyRequestsException",
        error_message: format!("Too many requests. Retry after {retry_after_seconds} seconds."),
        cause: None,
    }
}

#[cfg(test)]
mod tests;
