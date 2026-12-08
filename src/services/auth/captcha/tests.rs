use super::*;
use aster_forge_cache::{CacheBackend, CacheConfig, create_cache};
use aster_forge_utils::time::{Clock, ManualClock, SystemClock};
use std::sync::Arc;

/// A cache and a hand-driven clock, the two capabilities captcha checks read.
struct CaptchaState {
    cache: Arc<dyn CacheBackend>,
    clock: Arc<dyn Clock>,
}

impl crate::runtime::ClockRuntimeState for CaptchaState {
    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }
}

impl CacheRuntimeState for CaptchaState {
    fn cache(&self) -> &Arc<dyn CacheBackend> {
        &self.cache
    }
}

async fn state(clock: &ManualClock) -> CaptchaState {
    CaptchaState {
        cache: create_cache(
            &CacheConfig::default(),
            aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
            aster_forge_cache::CacheMetrics::disabled(),
        )
        .await
        .expect("test cache should build"),
        clock: Arc::new(clock.clone()),
    }
}

/// Stores a challenge answered by `answer` that expires `ttl_secs` after the
/// clock's current reading; the cache entry itself outlives it.
async fn store(state: &CaptchaState, id: &str, answer: &str, ttl_secs: i64) {
    let challenge = CaptchaChallengeState {
        answer_hash: answer_hash(answer),
        attempts: 0,
        max_attempts: 5,
        expires_at: state.clock.now() + Duration::seconds(ttl_secs),
    };
    store_challenge(state, id, &challenge, 3600).await;
}

#[tokio::test]
async fn a_challenge_expires_when_the_injected_clock_passes_its_deadline() {
    let clock = ManualClock::new(SystemClock.now());
    let state = state(&clock).await;

    store(&state, "live", "AB12", 120).await;
    clock.advance(chrono::TimeDelta::seconds(119));
    verify_answer(&state, "live", "ab12")
        .await
        .expect("a correct answer before the deadline passes");

    store(&state, "stale", "AB12", 120).await;
    clock.advance(chrono::TimeDelta::seconds(120));
    let error = verify_answer(&state, "stale", "AB12").await.unwrap_err();
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthCaptchaExpired);
    // The expired challenge is gone, so a retry reports it expired too.
    let error = verify_answer(&state, "stale", "AB12").await.unwrap_err();
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthCaptchaExpired);
}

#[test]
fn remaining_ttl_follows_the_reading_and_never_drops_below_one_second() {
    let now = SystemClock.now();
    let challenge = CaptchaChallengeState {
        answer_hash: String::new(),
        attempts: 0,
        max_attempts: 5,
        expires_at: now + Duration::seconds(90),
    };
    assert_eq!(remaining_ttl_secs(&challenge, now).unwrap(), 90);
    assert_eq!(
        remaining_ttl_secs(&challenge, now + Duration::seconds(200)).unwrap(),
        1
    );
}
