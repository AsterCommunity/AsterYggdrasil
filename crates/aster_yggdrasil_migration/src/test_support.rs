//! Shared helpers of this crate's tests.

use std::sync::Arc;

use aster_forge_db::clock::Clock;

/// The clock a test hands to `Migrator::run`: the system wall clock, as in production.
pub(crate) fn system_clock() -> Clock {
    Clock::new(Arc::new(aster_forge_utils::time::SystemClock))
}
