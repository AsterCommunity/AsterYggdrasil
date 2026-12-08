//! Per-account login failure backoff (AsterDrive's WebDAV Basic Auth model).
//!
//! IP rate limits do not see password spraying aimed at one account from many
//! addresses. This module counts failed password logins per **submitted
//! identifier** in the shared cache and, from the third failure inside a
//! 15 minute window, blocks further attempts for an exponentially growing
//! delay (2s, 4s, ... capped at 60s).
//!
//! Account-enumeration safety: the key is the normalized identifier exactly as
//! submitted, never the resolved account, and every caller records a failure
//! for unknown identifiers the same way as for wrong passwords. Unknown and
//! existing accounts therefore build up and leave backoff identically, and a
//! blocked attempt is rejected before any lookup or password hash for both.
//! The price is that a username and the same account's email address are
//! counted separately; linking them would reveal which email belongs to which
//! username.
//!
//! Lockout bounds: a blocked attempt is neither counted nor extends the block,
//! the block never exceeds [`MAX_BACKOFF_SECS`], failure slots expire on their
//! own after [`FAILURE_WINDOW_SECS`], and a successful login clears them. Each
//! failed attempt buys an attacker at most one minute of delay, but an
//! attacker who fails again as each block ends keeps the identifier blocked
//! for as long as they keep doing so (about one request per minute): the
//! design bounds each delay, it does not prevent a sustained per-identifier
//! denial. The login captcha raises the cost on the web login; Yggdrasil
//! `authenticate` has the per-IP limit and the per-username token bucket in
//! front of it.
//!
//! Callers own the ordering: admission checks run in the routes (after the
//! per-IP limit and the captcha on the web login, after the per-IP limit and
//! the per-username token bucket on Yggdrasil `authenticate`), outcomes are
//! recorded by the login services. A request the per-IP limit rejects never
//! reaches this module, so it neither counts nor extends a block.
//! The backoff follows the static `rate_limit.enabled` switch and needs a
//! memory or Redis cache; with the noop cache it never engages.

use aster_forge_cache::CacheExt;
use chrono::{DateTime, Utc};

use crate::runtime::{AppConfigRuntimeState, CacheRuntimeState};

const FAILURE_WINDOW_SECS: u64 = 15 * 60;
const FAILURE_THRESHOLD: u32 = 3;
/// Failures beyond this are not tracked: the backoff is already capped.
const FAILURE_SLOT_COUNT: u32 = 8;
const MAX_BACKOFF_SECS: u64 = 60;
const CACHE_PREFIX: &str = "auth:login-failure:";

/// The identifier is inside its backoff window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginBackoffActive {
    /// Whole seconds until the next attempt is admitted (at least 1).
    pub retry_after_seconds: u64,
}

/// Rejects the attempt while the identifier is backing off.
pub async fn check<S>(state: &S, identifier: &str) -> Result<(), LoginBackoffActive>
where
    S: AppConfigRuntimeState + CacheRuntimeState,
{
    if !state.config().rate_limit.enabled {
        return Ok(());
    }
    let key = backoff_key(identifier);
    let Some(blocked_until) = state.cache().get::<u64>(&key).await else {
        return Ok(());
    };
    // A deadline in the cache, compared and never stored: nothing a lock could make stale. An
    // unreadable host clock admits the attempt, whose session write then fails on the same
    // clock, so no login gets through it.
    let Ok(now) = crate::runtime::clock::read_time(state.clock()) else {
        return Ok(());
    };
    let now = unix_timestamp(now);
    if blocked_until > now {
        return Err(LoginBackoffActive {
            retry_after_seconds: blocked_until - now,
        });
    }
    // An expired deadline is left to its TTL: deleting it here could remove
    // a newer deadline written concurrently after this read.
    Ok(())
}

/// Counts one failed login for the identifier; returns the backoff it
/// started, if any.
///
/// Each failure claims the first free slot with an atomic set-if-absent, so
/// concurrent failures on several instances sharing a Redis cache never lose
/// a count, and every slot expires on its own 15 minutes after its failure.
/// The failure count is the number of live slots.
pub async fn record_failure<S>(state: &S, identifier: &str) -> Option<u64>
where
    S: AppConfigRuntimeState + CacheRuntimeState,
{
    if !state.config().rate_limit.enabled {
        return None;
    }
    for slot in 1..=FAILURE_SLOT_COUNT {
        if state
            .cache()
            .set_bytes_if_absent(
                &failure_slot_key(identifier, slot),
                vec![1],
                Some(FAILURE_WINDOW_SECS),
            )
            .await
        {
            break;
        }
    }
    // Count the live slots rather than trusting the claimed slot number: an
    // early slot can expire and be re-claimed while later ones still hold
    // failures from inside the window.
    let mut failure_count = 0_u32;
    for slot in 1..=FAILURE_SLOT_COUNT {
        if state
            .cache()
            .get_bytes(&failure_slot_key(identifier, slot))
            .await
            .is_some()
        {
            failure_count += 1;
        }
    }
    if failure_count < FAILURE_THRESHOLD {
        return None;
    }
    let backoff_secs = backoff_seconds(failure_count);
    // The deadline lives in the cache only; with an unreadable host clock no login can complete
    // (its session write fails on the same clock), so skipping the deadline lets none through.
    let now = crate::runtime::clock::read_time(state.clock()).ok()?;
    state
        .cache()
        .set(
            &backoff_key(identifier),
            &unix_timestamp(now).saturating_add(backoff_secs),
            Some(backoff_secs),
        )
        .await;
    tracing::debug!(
        failure_count,
        backoff_secs,
        "login identifier entered failure backoff"
    );
    Some(backoff_secs)
}

/// Forgets the identifier's failures after a successful login.
pub async fn clear<S>(state: &S, identifier: &str)
where
    S: AppConfigRuntimeState + CacheRuntimeState,
{
    if !state.config().rate_limit.enabled {
        return;
    }
    let mut keys = Vec::with_capacity(usize::try_from(FAILURE_SLOT_COUNT).unwrap_or(0) + 1);
    keys.push(backoff_key(identifier));
    keys.extend((1..=FAILURE_SLOT_COUNT).map(|slot| failure_slot_key(identifier, slot)));
    state.cache().delete_many(&keys).await;
}

/// 2s at the threshold, doubling per further failure, capped.
fn backoff_seconds(failure_count: u32) -> u64 {
    2_u64
        .checked_shl(failure_count.saturating_sub(FAILURE_THRESHOLD))
        .unwrap_or(MAX_BACKOFF_SECS)
        .min(MAX_BACKOFF_SECS)
}

/// Case- and whitespace-insensitive, hashed so raw identifiers never reach
/// the cache backend.
fn identifier_component(identifier: &str) -> String {
    aster_forge_crypto::sha256_hex(identifier.trim().to_lowercase().as_bytes())
}

fn failure_slot_key(identifier: &str, slot: u32) -> String {
    format!(
        "{CACHE_PREFIX}{}:slot:{slot}",
        identifier_component(identifier)
    )
}

fn backoff_key(identifier: &str) -> String {
    format!("{CACHE_PREFIX}{}:backoff", identifier_component(identifier))
}

fn unix_timestamp(now: DateTime<Utc>) -> u64 {
    u64::try_from(now.timestamp()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ClockRuntimeState;
    use crate::runtime::clock::Clock;
    use aster_forge_utils::time::SystemClock;
    use std::sync::Arc;

    struct BackoffState {
        config: Arc<crate::config::Config>,
        cache: Arc<dyn aster_forge_cache::CacheBackend>,
        clock: Clock,
    }

    impl ClockRuntimeState for BackoffState {
        fn clock(&self) -> &Clock {
            &self.clock
        }
    }

    impl AppConfigRuntimeState for BackoffState {
        fn config(&self) -> &Arc<crate::config::Config> {
            &self.config
        }
    }

    impl CacheRuntimeState for BackoffState {
        fn cache(&self) -> &Arc<dyn aster_forge_cache::CacheBackend> {
            &self.cache
        }
    }

    async fn state(enabled: bool) -> BackoffState {
        let mut config = crate::config::Config::default();
        config.rate_limit.enabled = enabled;
        BackoffState {
            config: Arc::new(config),
            cache: aster_forge_cache::create_cache(
                &aster_forge_cache::CacheConfig {
                    backend: "memory".to_string(),
                    ..Default::default()
                },
                aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
                aster_forge_cache::CacheMetrics::disabled(),
            )
            .await
            .expect("test cache should build"),
            clock: Clock::new(Arc::new(SystemClock)),
        }
    }

    #[tokio::test]
    async fn failures_escalate_to_the_cap_and_never_beyond() {
        let state = state(true).await;
        let mut started = Vec::new();
        for _ in 0..FAILURE_SLOT_COUNT + 4 {
            started.push(record_failure(&state, "alice").await);
        }
        assert_eq!(
            started,
            [
                None,
                None,
                Some(2),
                Some(4),
                Some(8),
                Some(16),
                Some(32),
                Some(60),
                Some(60),
                Some(60),
                Some(60),
                Some(60),
            ]
        );
        let blocked = check(&state, "alice").await.unwrap_err();
        assert!((1..=MAX_BACKOFF_SECS).contains(&blocked.retry_after_seconds));
        // Other identifiers are unaffected.
        assert_eq!(check(&state, "bob").await, Ok(()));

        clear(&state, "ALICE").await;
        assert_eq!(check(&state, "alice").await, Ok(()));
        assert_eq!(record_failure(&state, "alice").await, None);
    }

    #[tokio::test]
    async fn reclaimed_early_slot_still_counts_later_failures() {
        let state = state(true).await;
        // Failures in slots 2 and 3 are still inside the window, slot 1 has
        // expired: the next failure is the third live one.
        for slot in [2, 3] {
            state
                .cache()
                .set_bytes(&failure_slot_key("carol", slot), vec![1], Some(60))
                .await;
        }
        assert_eq!(record_failure(&state, "carol").await, Some(2));
        assert!(check(&state, "carol").await.is_err());
    }

    #[tokio::test]
    async fn disabled_switch_neither_counts_nor_blocks() {
        let state = state(false).await;
        for _ in 0..FAILURE_SLOT_COUNT {
            assert_eq!(record_failure(&state, "alice").await, None);
        }
        assert_eq!(check(&state, "alice").await, Ok(()));
    }

    #[test]
    fn backoff_starts_at_threshold_doubles_and_caps() {
        assert_eq!(backoff_seconds(3), 2);
        assert_eq!(backoff_seconds(4), 4);
        assert_eq!(backoff_seconds(5), 8);
        assert_eq!(backoff_seconds(6), 16);
        assert_eq!(backoff_seconds(7), 32);
        assert_eq!(backoff_seconds(8), MAX_BACKOFF_SECS);
        assert_eq!(backoff_seconds(u32::MAX), MAX_BACKOFF_SECS);
    }

    #[test]
    fn keys_are_hashed_and_normalized() {
        let key = failure_slot_key(" Alice@Example.com ", 1);
        assert!(!key.to_lowercase().contains("alice"));
        assert_eq!(key, failure_slot_key("alice@example.com", 1));
        assert_ne!(backoff_key("alice"), backoff_key("bob"));
    }
}
