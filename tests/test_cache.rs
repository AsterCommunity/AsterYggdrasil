//! Integration tests for cache backend contracts.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "Test-only code: fixture sizes and counters are literal constants far below any bound."
)]

use std::sync::Arc;

use aster_forge_cache::{
    CacheBackend, CacheBackendFailurePolicy, CacheConfig, CacheConfigProblem, CacheError, CacheExt,
    CacheGroup, CacheMetrics, FillOutcome, SetIfAbsent,
};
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

/// Builds `config`'s cache as startup does on a deployment without a shared runtime.
async fn create_cache(config: &CacheConfig) -> Result<Arc<dyn CacheBackend>, CacheError> {
    aster_forge_cache::create_cache(
        config,
        CacheBackendFailurePolicy::ReturnError,
        CacheMetrics::disabled(),
    )
    .await
}

/// [`create_cache`] for a configuration that must build.
async fn built_cache(config: &CacheConfig) -> Arc<dyn CacheBackend> {
    create_cache(config)
        .await
        .expect("the test cache should build")
}

async fn wait_for_redis_cache(endpoint: String) -> Arc<dyn CacheBackend> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let config = CacheConfig {
        backend: "redis".to_string(),
        endpoint: endpoint.into(),
        default_ttl: 60,
    };

    loop {
        if let Ok(cache) = create_cache(&config).await {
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
async fn unknown_cache_backend_is_refused() {
    let refused = create_cache(&cache_config("unknown-backend", 60))
        .await
        .err()
        .expect("an unknown backend should be refused");

    assert!(matches!(
        refused,
        CacheError::InvalidConfiguration {
            field: "backend",
            problem: CacheConfigProblem::UnknownBackend,
        }
    ));
}

#[tokio::test]
async fn memory_cache_round_trips_json_and_ignores_invalid_json() {
    let cache = built_cache(&cache_config("memory", 60)).await;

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
async fn memory_cache_delete_and_group_invalidation_remove_entries() {
    let cache = built_cache(&cache_config("memory", 60)).await;

    assert_delete_and_group_invalidation(&cache).await;
}

/// Group entries are gone after their group (or a parent group) is invalidated, plain keys are
/// untouched by it, and `delete` removes a plain key.
async fn assert_delete_and_group_invalidation(cache: &Arc<dyn CacheBackend>) {
    let folders = CacheGroup::new("folder");
    for (folder, value) in [(1, "one"), (2, "two")] {
        let group = folders.child(folder);
        let lookup = cache.lookup::<String>(&group, "entry").await;
        assert_eq!(lookup.value, None);
        assert_eq!(
            cache.fill(lookup.fill, &value, Some(60)).await,
            FillOutcome::Stored
        );
        assert_eq!(
            cache
                .lookup::<String>(&group, "entry")
                .await
                .value
                .as_deref(),
            Some(value)
        );
    }
    cache
        .set_bytes("other:1", b"three".to_vec(), Some(60))
        .await;

    cache.invalidate_group(&folders).await;

    for folder in [1, 2] {
        let lookup = cache
            .lookup::<String>(&folders.child(folder), "entry")
            .await;
        assert_eq!(lookup.value, None);
    }
    assert_eq!(cache.get_bytes("other:1").await, Some(b"three".to_vec()));

    cache.delete("other:1").await;
    assert_eq!(cache.get_bytes("other:1").await, None);
}

#[tokio::test]
async fn memory_cache_set_if_absent_is_atomic_for_concurrent_callers() {
    let cache = built_cache(&cache_config("memory", 60)).await;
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
        .filter(|value| *value == SetIfAbsent::Claimed)
        .count();

    assert_eq!(inserted, 1);
    assert!(cache.get_bytes("nonce").await.is_some());
}

#[tokio::test]
async fn memory_cache_zero_ttl_entries_expire_immediately() {
    let cache = built_cache(&cache_config("memory", 60)).await;

    cache.set_bytes("expired", b"value".to_vec(), Some(0)).await;
    assert_eq!(cache.get_bytes("expired").await, None);

    assert_eq!(
        cache
            .set_bytes_if_absent("zero-reservation", b"first".to_vec(), Some(0))
            .await,
        SetIfAbsent::Claimed
    );
    assert_eq!(cache.get_bytes("zero-reservation").await, None);
    assert_eq!(
        cache
            .set_bytes_if_absent("zero-reservation", b"second".to_vec(), Some(0))
            .await,
        SetIfAbsent::Claimed
    );
}

#[tokio::test]
async fn redis_backend_with_invalid_url_is_refused() {
    let refused = create_cache(&CacheConfig {
        backend: "redis".to_string(),
        endpoint: "not a redis url".into(),
        default_ttl: 60,
    })
    .await
    .err()
    .expect("an invalid Redis URL should be refused");

    assert!(
        !refused.is_unavailable(),
        "an invalid URL is a configuration error: {refused}"
    );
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

    assert_eq!(
        cache
            .set_bytes_if_absent("nonce", b"first".to_vec(), Some(60))
            .await,
        SetIfAbsent::Claimed
    );
    assert_eq!(
        cache
            .set_bytes_if_absent("nonce", b"second".to_vec(), Some(60))
            .await,
        SetIfAbsent::NotClaimed
    );
    assert_eq!(cache.get_bytes("nonce").await, Some(b"first".to_vec()));

    assert_delete_and_group_invalidation(&cache).await;
}
