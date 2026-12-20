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

/// The process's GCRA limiter on `cache` for `config`, reading `time_source`:
/// the system clock as startup builds it, or the test's manual clock when the
/// test must move time deterministically.
pub(super) async fn rate_limiter_for(
    cache: &std::sync::Arc<dyn aster_forge_cache::CacheBackend>,
    config: &aster_yggdrasil::config::RateLimitConfig,
    time_source: std::sync::Arc<dyn aster_forge_utils::time::TimeSource>,
) -> aster_forge_cache::GcraLimiter {
    aster_yggdrasil::api::middleware::rate_limit::start_rate_limiter(
        std::sync::Arc::clone(cache),
        config,
        time_source,
    )
    .await
    .expect("the test rate limiter should start")
}
