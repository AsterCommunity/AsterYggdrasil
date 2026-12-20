//! The process clock test states are built on.

/// The process clock over the system wall clock, as startup builds it.
pub(super) fn system_clock() -> aster_forge_db::clock::Clock {
    aster_yggdrasil::runtime::clock::system_clock()
}

/// A clock the test can move: every clone shares one reading, so the state's
/// stores, the captcha challenge's expiry and the GCRA limiter's budget
/// refills all advance together. Time-driven semantics (a budget refill, a
/// TTL window) become deterministic: `manual.set(later)` instead of sleeping.
pub(super) fn manual_clock() -> (
    aster_forge_db::clock::Clock,
    aster_forge_utils::time::ManualClock,
) {
    let start = system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let manual = aster_forge_utils::time::ManualClock::new(start);
    (
        aster_forge_db::clock::Clock::new(std::sync::Arc::new(manual.clone())),
        manual,
    )
}
