//! The wall clock for integration-test fixtures.

use std::sync::Arc;

use aster_forge_db::clock::{Clock, WaitBound};
use chrono::{DateTime, Utc};

/// A clock over the system wall clock, as production builds it.
pub fn system_clock() -> Clock {
    Clock::new(Arc::new(aster_forge_utils::time::SystemClock))
}

/// The system wall clock for test fixtures (seeded rows, request bodies, a `ManualClock`'s start):
/// a reading no lock precedes, through the same `Clock` handle the product reads, since the
/// clippy contract refuses reading a `TimeSource` directly.
pub fn wall_now() -> DateTime<Utc> {
    system_clock()
        .now_unlocked(WaitBound::NoLock)
        .expect("the system clock should read a storable time")
}
