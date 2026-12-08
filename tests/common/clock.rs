//! The wall clock for integration-test fixtures.

use std::sync::Arc;

use aster_forge_db::clock::{Clock, WaitBound};
use chrono::{DateTime, Utc};

/// The system wall clock for test fixtures (seeded rows, request bodies, a `ManualClock`'s start):
/// a reading no lock precedes, through the same `Clock` handle the product reads, since the
/// clippy contract refuses reading a `TimeSource` directly.
pub fn wall_now() -> DateTime<Utc> {
    Clock::new(Arc::new(aster_forge_utils::time::SystemClock))
        .now_unlocked(WaitBound::NoLock)
        .expect("the system clock should read a storable time")
}
