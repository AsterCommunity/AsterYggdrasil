//! Per-IP rate limit tiers and the Redis eviction policy against a real Redis
//! (requires Docker).
//!
//! On a Redis cache every tier is one deployment-wide limit. While Redis gives
//! no decision, the credential tiers refuse requests and the other tiers fall
//! back to a per-process bucket; at startup, `rate_limit.redis_eviction`
//! decides whether a Redis that may evict buckets is accepted.

use std::sync::Arc;

use actix_web::{App, HttpResponse, test as actix_test, web};
use aster_forge_cache::{CacheConfig, GcraLimiter, RedisEvictionPolicy, create_cache};
use aster_forge_utils::net::TrustedProxies;
use aster_yggdrasil::api::middleware::rate_limit::IpRateLimits;
use aster_yggdrasil::api::middleware::yggdrasil_rate_limit::YggdrasilRateLimiter;
use aster_yggdrasil::config::RateLimitConfig;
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
        if let Ok(cache) = create_cache(
            &config,
            aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
            aster_forge_cache::CacheMetrics::disabled(),
        )
        .await
        {
            return cache;
        }
        assert!(
            Instant::now() < deadline,
            "Redis test container did not accept cache connections before timeout"
        );
        sleep(Duration::from_millis(100)).await;
    }
}

/// The login identifier the Yggdrasil routes key the username limits on.
fn login(name: &str) -> aster_forge_validation::login::LoginIdentifier {
    aster_yggdrasil::services::auth::credentials::parse_identifier(name)
        .expect("the test name should parse as a login identifier")
}

#[actix_web::test]
async fn credential_tiers_refuse_and_other_tiers_fall_back_while_redis_is_down() {
    let (container, endpoint) = start_redis(&[]).await;
    let config = RateLimitConfig {
        enabled: true,
        ..Default::default()
    };
    let limiter = GcraLimiter::new(
        redis_cache(&endpoint).await,
        config.redis_eviction,
        Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("the Redis container passes the GCRA startup checks");
    let limits = IpRateLimits::from_config(&config, &TrustedProxies::default(), &limiter)
        .expect("the default tiers build");
    let usernames = YggdrasilRateLimiter::from_config(&config, &limiter)
        .expect("the per-username limiters build");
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
    assert!(
        usernames
            .check_authenticate(&login("Steve"))
            .await
            .is_none()
    );
    assert!(usernames.check_signout(&login("Steve")).await.is_none());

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
    // The per-username authenticate and signout limits guard credentials too.
    assert!(
        usernames.check_authenticate(&login("Alex")).await.is_some(),
        "authenticate must refuse without a shared decision"
    );
    assert!(
        usernames.check_signout(&login("Alex")).await.is_some(),
        "signout must refuse without a shared decision"
    );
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
        GcraLimiter::new(
            Arc::clone(&cache),
            default.redis_eviction,
            Arc::new(aster_forge_utils::time::SystemClock)
        )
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
    GcraLimiter::new(
        cache,
        accepted.redis_eviction,
        Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("an accepted eviction risk starts");

    assert!(
        toml::from_str::<RateLimitConfig>("redis_eviction = \"evict\"").is_err(),
        "an unknown policy is refused at load"
    );
}
