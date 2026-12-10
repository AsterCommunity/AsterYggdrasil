//! The process clock.

use std::sync::Arc;

use aster_forge_db::clock::Clock;

/// The process's clock over the system wall clock. Startup builds it once and
/// hands it to every Forge store and runtime it starts; tests that do not
/// control time use it too.
#[must_use]
pub fn system_clock() -> Clock {
    Clock::new(Arc::new(aster_forge_utils::time::SystemClock))
}
