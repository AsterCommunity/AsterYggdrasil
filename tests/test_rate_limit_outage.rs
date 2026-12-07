//! Rate limit tiers and the Redis eviction policy against a real Redis
//! (requires Docker).
//!
//! On a Redis cache every tier is one deployment-wide limit: two instances,
//! each with its own Redis connection and GCRA limiter as separate processes
//! have, share one Yggdrasil `authenticate` limit per username. While Redis
//! gives no decision, the credential tiers (per IP and per username) refuse
//! requests and the other tiers fall back to a per-process bucket; at startup,
//! `rate_limit.redis_eviction` decides whether a Redis that may evict buckets
//! is accepted.

use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

use actix_web::{App, HttpResponse, test as actix_test, web};
use aster_forge_cache::{CacheConfig, GcraLimiter, RedisEvictionPolicy, create_cache};
use aster_forge_utils::net::TrustedProxies;
use aster_yggdrasil::api::middleware::rate_limit::IpRateLimits;
use aster_yggdrasil::api::middleware::yggdrasil_rate_limit::YggdrasilRateLimiter;
use aster_yggdrasil::config::{RateLimitConfig, RateLimitTier};
use testcontainers::{
    ContainerAsync, GenericImage, ImageExt,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::time::{Duration, Instant, sleep};

/// Starts Redis with `args` passed to `redis-server`.
async fn start_redis(args: &[&str]) -> (ContainerAsync<GenericImage>, String) {
    let command = std::iter::once("redis-server")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let container = GenericImage::new("redis", "7-alpine")
        .with_exposed_port(IntoContainerPort::tcp(6379))
        .with_wait_for(WaitFor::message_on_stdout("Ready to accept connections"))
        .with_cmd(command)
        .start()
        .await
        .expect("failed to start Redis test container");
    let port = container
        .get_host_port_ipv4(IntoContainerPort::tcp(6379))
        .await
        .expect("resolve mapped Redis port");
    (container, format!("redis://127.0.0.1:{port}/0"))
}

/// A Redis cache, waiting until the container accepts connections (the memory
/// fallback is refused, so a test never passes on a private bucket).
async fn redis_cache(endpoint: &str) -> Arc<dyn aster_forge_cache::CacheBackend> {
    let config = CacheConfig {
        backend: "redis".to_string(),
        endpoint: endpoint.to_string().into(),
        default_ttl: 60,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let cache = create_cache(&config, aster_forge_cache::CacheMetrics::disabled()).await;
        if cache.backend_name() == "redis" {
            return cache;
        }
        assert!(
            Instant::now() < deadline,
            "Redis test container did not accept cache connections before timeout"
        );
        sleep(Duration::from_millis(100)).await;
    }
}

#[actix_web::test]
async fn credential_tiers_refuse_and_other_tiers_fall_back_while_redis_is_down() {
    let (container, endpoint) = start_redis(&[]).await;
    let config = RateLimitConfig {
        enabled: true,
        ..Default::default()
    };
    let limiter = GcraLimiter::new(redis_cache(&endpoint).await, config.redis_eviction)
        .await
        .expect("the Redis container passes the GCRA startup checks");
    let limits = IpRateLimits::from_config(&config, &TrustedProxies::default(), &limiter)
        .expect("the default tiers build");
    let ok = || async { HttpResponse::Ok().finish() };
    let app = actix_test::init_service(
        App::new()
            .service(web::resource("/auth").wrap(limits.auth()).to(ok))
            .service(
                web::resource("/yggdrasil-auth")
                    .wrap(limits.yggdrasil_auth())
                    .to(ok),
            )
            .service(web::resource("/public").wrap(limits.public()).to(ok))
            .service(web::resource("/api").wrap(limits.api()).to(ok))
            .service(
                web::resource("/yggdrasil-api")
                    .wrap(limits.yggdrasil_api())
                    .to(ok),
            )
            .service(web::resource("/write").wrap(limits.write()).to(ok)),
    )
    .await;
    let status = |path: &'static str| {
        let request = actix_test::TestRequest::get()
            .uri(path)
            .peer_addr("198.51.100.30:12345".parse().unwrap())
            .to_request();
        let app = &app;
        async move { actix_test::call_service(app, request).await.status() }
    };
    let paths = [
        "/auth",
        "/yggdrasil-auth",
        "/public",
        "/api",
        "/yggdrasil-api",
        "/write",
    ];
    for path in paths {
        assert_eq!(status(path).await, 200, "{path} admits while Redis decides");
    }

    container
        .stop_with_timeout(Some(0))
        .await
        .expect("the Redis container should stop");

    for path in ["/auth", "/yggdrasil-auth"] {
        assert_eq!(
            status(path).await,
            429,
            "{path} guards credentials and must refuse without a shared decision"
        );
    }
    for path in ["/public", "/api", "/yggdrasil-api", "/write"] {
        assert_eq!(
            status(path).await,
            200,
            "{path} must fall back to its per-process bucket"
        );
    }
}

#[tokio::test]
async fn an_evicting_redis_is_refused_unless_the_risk_is_accepted() {
    let (_container, endpoint) =
        start_redis(&["--maxmemory", "64mb", "--maxmemory-policy", "allkeys-lru"]).await;
    let cache = redis_cache(&endpoint).await;

    let default: RateLimitConfig = toml::from_str("enabled = true").unwrap();
    assert_eq!(
        default.redis_eviction,
        RedisEvictionPolicy::RequireNoEviction
    );
    assert!(
        GcraLimiter::new(Arc::clone(&cache), default.redis_eviction)
            .await
            .is_err(),
        "the default policy must refuse a Redis that may evict buckets"
    );

    let accepted: RateLimitConfig =
        toml::from_str("redis_eviction = \"accept_eviction_risk\"").unwrap();
    assert_eq!(
        accepted.redis_eviction,
        RedisEvictionPolicy::AcceptEvictionRisk
    );
    GcraLimiter::new(cache, accepted.redis_eviction)
        .await
        .expect("an accepted eviction risk starts");

    assert!(
        toml::from_str::<RateLimitConfig>("redis_eviction = \"evict\"").is_err(),
        "an unknown policy is refused at load"
    );
}

/// One instance's GCRA limiter on its own Redis connection, under the
/// configured eviction policy, as startup builds it.
async fn instance(endpoint: &str, config: &RateLimitConfig) -> GcraLimiter {
    GcraLimiter::new(redis_cache(endpoint).await, config.redis_eviction)
        .await
        .expect("the Redis container passes the GCRA startup checks")
}

#[tokio::test]
async fn authenticate_is_one_limit_per_username_across_instances() {
    let (_container, endpoint) = start_redis(&[]).await;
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
async fn per_username_tiers_refuse_while_redis_is_down() {
    let (container, endpoint) = start_redis(&[]).await;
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
