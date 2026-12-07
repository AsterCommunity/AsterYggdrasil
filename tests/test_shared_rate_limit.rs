//! Deployment-wide rate limits on a shared Redis (requires Docker).
//!
//! Each instance below has its own Redis connection and its own GCRA limiter,
//! as separate processes have. On one Redis they enforce one Yggdrasil
//! `authenticate` limit per username, the same as a single instance would.

use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

use aster_forge_cache::{CacheConfig, GcraLimiter, create_cache};
use aster_yggdrasil::api::middleware::yggdrasil_rate_limit::YggdrasilRateLimiter;
use aster_yggdrasil::config::{RateLimitConfig, RateLimitTier};
use testcontainers::{
    ContainerAsync, GenericImage,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::time::{Duration, Instant, sleep};

async fn start_redis() -> (ContainerAsync<GenericImage>, String) {
    let container = GenericImage::new("redis", "7-alpine")
        .with_exposed_port(IntoContainerPort::tcp(6379))
        .with_wait_for(WaitFor::message_on_stdout("Ready to accept connections"))
        .start()
        .await
        .expect("failed to start Redis test container");
    let port = container
        .get_host_port_ipv4(IntoContainerPort::tcp(6379))
        .await
        .expect("resolve mapped Redis port");
    (container, format!("redis://127.0.0.1:{port}/0"))
}

/// One instance's limiter: a Redis cache of its own (the memory fallback is
/// refused, so the test cannot pass on two private buckets) under the
/// product's configured eviction policy, as startup builds it.
async fn instance(endpoint: &str, config: &RateLimitConfig) -> GcraLimiter {
    let cache_config = CacheConfig {
        backend: "redis".to_string(),
        endpoint: endpoint.to_string().into(),
        default_ttl: 60,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let cache = loop {
        let cache = create_cache(&cache_config, aster_forge_cache::CacheMetrics::disabled()).await;
        if cache.backend_name() == "redis" {
            break cache;
        }
        assert!(
            Instant::now() < deadline,
            "Redis test container did not accept cache connections before timeout"
        );
        sleep(Duration::from_millis(100)).await;
    };
    GcraLimiter::new(Arc::clone(&cache), config.redis_eviction)
        .await
        .expect("the Redis container passes the GCRA startup checks")
}

#[tokio::test]
async fn authenticate_is_one_limit_per_username_across_instances() {
    let (_container, endpoint) = start_redis().await;
    let config = RateLimitConfig {
        enabled: true,
        auth: RateLimitTier {
            seconds_per_request: NonZeroU64::new(60).unwrap(),
            burst_size: NonZeroU32::new(2).unwrap(),
        },
        ..Default::default()
    };
    let first = YggdrasilRateLimiter::from_config(&config, &instance(&endpoint, &config).await)
        .expect("first instance limiter");
    let second = YggdrasilRateLimiter::from_config(&config, &instance(&endpoint, &config).await)
        .expect("second instance limiter");
    let username = format!("Steve{}", uuid::Uuid::new_v4().simple());

    // The burst of two is spent across both instances, including a case and
    // whitespace variant of the same username.
    assert!(first.check_authenticate(&username).await.is_none());
    assert!(
        second
            .check_authenticate(&format!("  {}  ", username.to_uppercase()))
            .await
            .is_none()
    );
    for (instance, limiter) in [("first", &first), ("second", &second)] {
        let rejection = limiter
            .check_authenticate(&username)
            .await
            .unwrap_or_else(|| panic!("the {instance} instance must see the shared burst spent"));
        assert!(
            (1..=60).contains(&rejection.retry_after_seconds()),
            "{instance}: {}",
            rejection.retry_after_seconds()
        );
    }

    // Other usernames and the signout bucket are separate limits.
    let other = format!("Alex{}", uuid::Uuid::new_v4().simple());
    assert!(second.check_authenticate(&other).await.is_none());
    assert!(first.check_signout(&username).await.is_none());
}

/// Both per-username tiers guard credentials, so they refuse while the shared
/// store gives no decision instead of falling back to per-instance buckets
/// that would multiply the limit by the instance count.
#[tokio::test]
async fn credential_tiers_refuse_while_the_shared_store_is_down() {
    let (container, endpoint) = start_redis().await;
    let config = RateLimitConfig {
        enabled: true,
        ..Default::default()
    };
    let limiter = YggdrasilRateLimiter::from_config(&config, &instance(&endpoint, &config).await)
        .expect("instance limiter");
    let username = format!("Steve{}", uuid::Uuid::new_v4().simple());
    assert!(limiter.check_authenticate(&username).await.is_none());

    container
        .stop_with_timeout(Some(0))
        .await
        .expect("the Redis container should stop");
    let fresh = format!("Alex{}", uuid::Uuid::new_v4().simple());
    assert!(
        limiter.check_authenticate(&fresh).await.is_some(),
        "authenticate must refuse without a shared decision"
    );
    assert!(
        limiter.check_signout(&fresh).await.is_some(),
        "signout must refuse without a shared decision"
    );
}
