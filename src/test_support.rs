//! Hooks the integration tests under `tests/` need into the library, behind the `test-support`
//! feature. Only the crate's own dev-dependency on itself turns the feature on; release builds
//! never compile this module.

use aster_forge_tasks::TaskConsumers;

use crate::runtime::AppState;

/// The product's task consumers, for `run_due` in integration tests. A one-line call on purpose:
/// [`crate::runtime::tasks::task_consumers`] stays `pub(crate)`, and Rust refuses to `pub use` a
/// `pub(crate)` item (E0364), so this function is its only public entry.
#[must_use]
pub fn task_consumers(state: &AppState) -> TaskConsumers {
    crate::runtime::tasks::task_consumers(state)
}
