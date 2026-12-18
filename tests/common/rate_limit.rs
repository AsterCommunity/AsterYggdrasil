//! Test cache and GCRA rate limiter builders, as startup builds them.

/// Builds `config`'s cache as startup does, failing the test when it cannot.
pub(super) async fn test_cache(
    config: &aster_forge_cache::CacheConfig,
) -> std::sync::Arc<dyn aster_forge_cache::CacheBackend> {
    aster_forge_cache::create_cache(
        config,
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("the test cache should build")
}

/// The process's GCRA limiter on `cache`, as startup builds it, with the default tiers.
pub(super) async fn rate_limiter(
    cache: &std::sync::Arc<dyn aster_forge_cache::CacheBackend>,
) -> aster_forge_cache::GcraLimiter {
    rate_limiter_for(cache, &aster_yggdrasil::config::RateLimitConfig::default()).await
}

/// The process's GCRA limiter on `cache` for `config`, as startup builds it.
pub(super) async fn rate_limiter_for(
    cache: &std::sync::Arc<dyn aster_forge_cache::CacheBackend>,
    config: &aster_yggdrasil::config::RateLimitConfig,
) -> aster_forge_cache::GcraLimiter {
    aster_yggdrasil::api::middleware::rate_limit::start_rate_limiter(
        std::sync::Arc::clone(cache),
        config,
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await
    .expect("the test rate limiter should start")
}
