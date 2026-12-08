//! Integration tests for cache backend contracts.

use std::sync::Arc;

use aster_forge_cache::{CacheConfig, CacheExt, create_cache};
use testcontainers::{
    GenericImage,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::time::{Duration, Instant, sleep};

fn cache_config(backend: &str, default_ttl: u64) -> CacheConfig {
    CacheConfig {
        backend: backend.to_string(),
        endpoint: String::new().into(),
        default_ttl,
    }
}

async fn wait_for_redis_cache(endpoint: String) -> Arc<dyn aster_forge_cache::CacheBackend> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let config = CacheConfig {
        backend: "redis".to_string(),
        endpoint: endpoint.into(),
        default_ttl: 60,
    };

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

#[tokio::test]
async fn unknown_cache_backend_is_refused_even_with_the_memory_fallback() {
    let error = create_cache(
        &cache_config("unknown-backend", 60),
        aster_forge_cache::CacheBackendFailurePolicy::FallbackToMemory,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .err()
    .expect("an unknown backend is a configuration error");
    assert!(!error.is_unavailable(), "{error}");
}

#[tokio::test]
async fn memory_cache_round_trips_json_and_ignores_invalid_json() {
    let cache = create_cache(
        &cache_config("memory", 60),
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");

    assert_eq!(cache.backend_name(), "memory");
    cache.set("json", &vec!["alpha", "beta"], Some(60)).await;
    let stored = cache.get::<Vec<String>>("json").await.unwrap();
    assert_eq!(stored, vec!["alpha".to_string(), "beta".to_string()]);

    cache
        .set_bytes("json", b"not-json".to_vec(), Some(60))
        .await;
    assert_eq!(cache.get::<Vec<String>>("json").await, None);
}

#[tokio::test]
async fn memory_cache_delete_and_invalidate_prefix_remove_entries_and_reservations() {
    let cache = create_cache(
        &cache_config("memory", 60),
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");

    cache.set_bytes("folder:1", b"one".to_vec(), Some(60)).await;
    cache.set_bytes("folder:2", b"two".to_vec(), Some(60)).await;
    cache
        .set_bytes("other:1", b"three".to_vec(), Some(60))
        .await;
    assert!(
        cache
            .set_bytes_if_absent("folder:reserved", b"reserved".to_vec(), Some(60))
            .await
    );

    cache.invalidate_prefix("folder:").await;

    assert_eq!(cache.get_bytes("folder:1").await, None);
    assert_eq!(cache.get_bytes("folder:2").await, None);
    assert_eq!(cache.get_bytes("other:1").await, Some(b"three".to_vec()));
    assert!(
        cache
            .set_bytes_if_absent("folder:reserved", b"new".to_vec(), Some(60))
            .await
    );

    cache.delete("other:1").await;
    assert_eq!(cache.get_bytes("other:1").await, None);
}

#[tokio::test]
async fn memory_cache_set_if_absent_is_atomic_for_concurrent_callers() {
    let cache = create_cache(
        &cache_config("memory", 60),
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    let mut tasks = Vec::new();

    for i in 0..24 {
        let cache = cache.clone();
        tasks.push(tokio::spawn(async move {
            cache
                .set_bytes_if_absent("nonce", format!("value-{i}").into_bytes(), Some(60))
                .await
        }));
    }

    let inserted = futures::future::join_all(tasks)
        .await
        .into_iter()
        .map(|result| result.expect("cache reservation task should not panic"))
        .filter(|value| *value)
        .count();

    assert_eq!(inserted, 1);
    assert!(cache.get_bytes("nonce").await.is_some());
}

#[tokio::test]
async fn memory_cache_zero_ttl_entries_expire_immediately() {
    let cache = create_cache(
        &cache_config("memory", 60),
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");

    cache.set_bytes("expired", b"value".to_vec(), Some(0)).await;
    assert_eq!(cache.get_bytes("expired").await, None);

    assert!(
        cache
            .set_bytes_if_absent("zero-reservation", b"first".to_vec(), Some(0))
            .await
    );
    assert_eq!(cache.get_bytes("zero-reservation").await, None);
    assert!(
        cache
            .set_bytes_if_absent("zero-reservation", b"second".to_vec(), Some(0))
            .await
    );
}

#[tokio::test]
async fn redis_backend_with_invalid_url_is_refused_even_with_the_memory_fallback() {
    let error = create_cache(
        &CacheConfig {
            backend: "redis".to_string(),
            endpoint: "not a redis url".into(),
            default_ttl: 60,
        },
        aster_forge_cache::CacheBackendFailurePolicy::FallbackToMemory,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .err()
    .expect("an invalid Redis URL is a configuration error");
    assert!(!error.is_unavailable(), "{error}");
}

#[tokio::test]
async fn unreachable_redis_falls_back_to_memory_only_when_allowed() {
    let config = CacheConfig {
        backend: "redis".to_string(),
        endpoint: "redis://127.0.0.1:1/0".into(),
        default_ttl: 60,
    };
    let cache = create_cache(
        &config,
        aster_forge_cache::CacheBackendFailurePolicy::FallbackToMemory,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("an unreachable Redis falls back under FallbackToMemory");
    assert_eq!(cache.backend_name(), "memory");
    cache
        .set_bytes("fallback", b"value".to_vec(), Some(60))
        .await;
    assert_eq!(cache.get_bytes("fallback").await, Some(b"value".to_vec()));

    let error = create_cache(
        &config,
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .err()
    .expect("an unreachable Redis is an error under ReturnError");
    assert!(error.is_unavailable(), "{error}");
}

#[tokio::test]
async fn redis_cache_round_trips_against_real_redis_container() {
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
    let cache = wait_for_redis_cache(format!("redis://127.0.0.1:{port}/0")).await;

    assert_eq!(cache.backend_name(), "redis");
    cache.health_check().await.unwrap();

    cache.set("json", &vec!["alpha", "beta"], Some(60)).await;
    assert_eq!(
        cache.get::<Vec<String>>("json").await.unwrap(),
        vec!["alpha".to_string(), "beta".to_string()]
    );

    cache.set_bytes("bytes", b"value".to_vec(), Some(60)).await;
    assert_eq!(cache.get_bytes("bytes").await, Some(b"value".to_vec()));

    assert!(
        cache
            .set_bytes_if_absent("nonce", b"first".to_vec(), Some(60))
            .await
    );
    assert!(
        !cache
            .set_bytes_if_absent("nonce", b"second".to_vec(), Some(60))
            .await
    );
    assert_eq!(cache.get_bytes("nonce").await, Some(b"first".to_vec()));

    cache.set_bytes("folder:1", b"one".to_vec(), Some(60)).await;
    cache.set_bytes("folder:2", b"two".to_vec(), Some(60)).await;
    cache
        .set_bytes("other:1", b"three".to_vec(), Some(60))
        .await;
    cache.invalidate_prefix("folder:").await;
    assert_eq!(cache.get_bytes("folder:1").await, None);
    assert_eq!(cache.get_bytes("folder:2").await, None);
    assert_eq!(cache.get_bytes("other:1").await, Some(b"three".to_vec()));

    cache.delete("other:1").await;
    assert_eq!(cache.get_bytes("other:1").await, None);
}
