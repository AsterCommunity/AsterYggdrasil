use super::YggdrasilRateLimiter;
use crate::config::RateLimitConfig;
use crate::runtime::test_support::memory_rate_limiter;
use aster_forge_cache::GcraLimitConfig;
use aster_forge_middleware::rate_limit::RateLimitMetrics;
use std::num::{NonZeroU32, NonZeroU64};

async fn strict_limiter(enabled: bool) -> YggdrasilRateLimiter {
    let config = RateLimitConfig {
        enabled,
        auth: GcraLimitConfig::new(NonZeroU64::new(60).unwrap(), NonZeroU32::new(1).unwrap())
            .unwrap(),
        ..Default::default()
    };
    YggdrasilRateLimiter::new(
        &memory_rate_limiter().await,
        &config,
        &RateLimitMetrics::disabled(),
    )
}

#[tokio::test]
async fn disabled_limiter_does_not_reject() {
    let limiter = strict_limiter(false).await;

    assert!(
        limiter
            .check_authenticate("admin@example.com")
            .await
            .is_none()
    );
    assert!(
        limiter
            .check_authenticate("admin@example.com")
            .await
            .is_none()
    );
    assert!(limiter.check_signout("admin@example.com").await.is_none());
    assert!(limiter.check_signout("admin@example.com").await.is_none());
}

#[tokio::test]
async fn authenticate_and_signout_have_separate_buckets() {
    let limiter = strict_limiter(true).await;

    assert!(
        limiter
            .check_authenticate("admin@example.com")
            .await
            .is_none()
    );
    assert!(
        limiter
            .check_authenticate("admin@example.com")
            .await
            .is_some()
    );
    assert!(limiter.check_signout("admin@example.com").await.is_none());
    assert!(limiter.check_signout("admin@example.com").await.is_some());
}

#[tokio::test]
async fn authenticate_bucket_is_keyed_by_normalized_username() {
    let limiter = strict_limiter(true).await;

    assert!(
        limiter
            .check_authenticate("Admin@Example.com")
            .await
            .is_none()
    );
    assert!(
        limiter
            .check_authenticate("other@example.com")
            .await
            .is_none()
    );
    assert!(
        limiter
            .check_authenticate(" admin@example.com ")
            .await
            .is_some()
    );
}

#[tokio::test]
async fn signout_bucket_is_keyed_by_normalized_username() {
    let limiter = strict_limiter(true).await;

    assert!(limiter.check_signout("Admin@Example.com").await.is_none());
    assert!(limiter.check_signout("other@example.com").await.is_none());
    assert!(limiter.check_signout(" admin@example.com ").await.is_some());
}
