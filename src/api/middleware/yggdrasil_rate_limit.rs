//! Yggdrasil protocol rate limiting helpers.

use crate::api::middleware::rate_limit::forge_tier;
use crate::config::RateLimitConfig;
use crate::errors::Result;
use aster_forge_cache::{GcraFallback, GcraLimiter};
use aster_forge_middleware::actix::rate_limit::{NormalizedStringRateLimiter, RateLimitRejection};
use aster_forge_validation::login::LoginIdentifier;
use aster_yggdrasil_protocol::YggdrasilErrorBody;
use std::sync::Arc;

/// Per-username rate limiter for Yggdrasil protocol endpoints that accept a
/// plain-text account identifier.
///
/// Keeps separate buckets for authenticate and signout so one exhausted flow
/// cannot lock the other out. A bucket is keyed on the parsed
/// [`LoginIdentifier`], the value the account lookup uses, so every spelling
/// that reaches one account shares its quota.
#[derive(Clone)]
pub struct YggdrasilRateLimiter {
    authenticate: Arc<NormalizedStringRateLimiter>,
    signout: Arc<NormalizedStringRateLimiter>,
}

impl YggdrasilRateLimiter {
    /// Builds both bucket families from the static rate limit config on the
    /// process's one GCRA limiter; when the feature is disabled every check
    /// passes. Both guard credentials, so they refuse while a shared store is
    /// unavailable.
    ///
    /// # Errors
    /// A configuration error when the `auth` tier's span exceeds the shared limit.
    pub fn from_config(config: &RateLimitConfig, limiter: &GcraLimiter) -> Result<Self> {
        let keyed = |id| {
            Ok::<_, crate::errors::AsterError>(Arc::new(NormalizedStringRateLimiter::new(
                config.enabled,
                limiter,
                forge_tier(id, &config.auth, GcraFallback::Refuse)?,
            )))
        };
        Ok(Self {
            authenticate: keyed(crate::components::RATE_LIMIT_AUTHENTICATE_TIER)?,
            signout: keyed(crate::components::RATE_LIMIT_SIGNOUT_TIER)?,
        })
    }

    /// Consumes one authenticate slot of `identifier`, returning a rejection
    /// when the bucket is exhausted.
    pub async fn check_authenticate(
        &self,
        identifier: &LoginIdentifier,
    ) -> Option<YggdrasilRateLimitRejection> {
        check(&self.authenticate, identifier).await
    }

    /// Consumes one signout slot of `identifier`, returning a rejection when
    /// the bucket is exhausted.
    pub async fn check_signout(
        &self,
        identifier: &LoginIdentifier,
    ) -> Option<YggdrasilRateLimitRejection> {
        check(&self.signout, identifier).await
    }
}

async fn check(
    limiter: &NormalizedStringRateLimiter,
    identifier: &LoginIdentifier,
) -> Option<YggdrasilRateLimitRejection> {
    limiter
        .check(identifier.canonical())
        .await
        .map(|inner| YggdrasilRateLimitRejection { inner })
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
/// by the per-IP limiter, the per-username token bucket and the login failure
/// backoff so a launcher sees one shape for all of them.
pub fn too_many_requests_response(retry_after_seconds: u64) -> actix_web::HttpResponse {
    actix_web::HttpResponse::TooManyRequests()
        .insert_header(("Retry-After", retry_after_seconds.to_string()))
        .json(too_many_requests_body(retry_after_seconds))
}

/// Rejection factory for the per-IP limiter on Yggdrasil endpoints; Forge has
/// already set the status and `Retry-After` on the builder.
pub fn ip_rate_limit_response(
    retry_after_seconds: u64,
    mut response: actix_web::HttpResponseBuilder,
) -> actix_web::HttpResponse {
    response.json(too_many_requests_body(retry_after_seconds))
}

fn too_many_requests_body(retry_after_seconds: u64) -> YggdrasilErrorBody {
    YggdrasilErrorBody {
        error: "TooManyRequestsException",
        error_message: format!("Too many requests. Retry after {retry_after_seconds} seconds."),
        cause: None,
    }
}

#[cfg(test)]
mod tests {
    use super::YggdrasilRateLimiter;
    use crate::config::{RateLimitConfig, RateLimitTier};
    use aster_forge_validation::login::LoginIdentifier;
    use std::num::{NonZeroU32, NonZeroU64};

    fn identifier(input: &str) -> LoginIdentifier {
        LoginIdentifier::parse(input, &crate::config::auth_runtime::USERNAME_POLICY).unwrap()
    }

    fn strict_config(enabled: bool) -> RateLimitConfig {
        RateLimitConfig {
            enabled,
            auth: RateLimitTier {
                seconds_per_request: NonZeroU64::new(60).unwrap(),
                burst_size: NonZeroU32::new(1).unwrap(),
            },
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn disabled_limiter_does_not_reject() {
        let limiter = YggdrasilRateLimiter::from_config(
            &strict_config(false),
            &crate::runtime::test_support::memory_rate_limiter().await,
        )
        .unwrap();

        assert!(
            limiter
                .check_authenticate(&identifier("admin@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_authenticate(&identifier("admin@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_signout(&identifier("admin@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_signout(&identifier("admin@example.com"))
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn authenticate_and_signout_have_separate_buckets() {
        let limiter = YggdrasilRateLimiter::from_config(
            &strict_config(true),
            &crate::runtime::test_support::memory_rate_limiter().await,
        )
        .unwrap();

        assert!(
            limiter
                .check_authenticate(&identifier("admin@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_authenticate(&identifier("admin@example.com"))
                .await
                .is_some()
        );
        assert!(
            limiter
                .check_signout(&identifier("admin@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_signout(&identifier("admin@example.com"))
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn authenticate_bucket_is_keyed_by_the_parsed_identifier() {
        let limiter = YggdrasilRateLimiter::from_config(
            &strict_config(true),
            &crate::runtime::test_support::memory_rate_limiter().await,
        )
        .unwrap();

        assert!(
            limiter
                .check_authenticate(&identifier("Admin@Example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_authenticate(&identifier("other@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_authenticate(&identifier(" admin@example.com "))
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn signout_bucket_is_keyed_by_the_parsed_identifier() {
        let limiter = YggdrasilRateLimiter::from_config(
            &strict_config(true),
            &crate::runtime::test_support::memory_rate_limiter().await,
        )
        .unwrap();

        assert!(
            limiter
                .check_signout(&identifier("Admin@Example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_signout(&identifier("other@example.com"))
                .await
                .is_none()
        );
        assert!(
            limiter
                .check_signout(&identifier(" admin@example.com "))
                .await
                .is_some()
        );
    }
}
