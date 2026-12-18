//! The process clock test states are built on.

/// The process clock over the system wall clock, as startup builds it.
pub(super) fn system_clock() -> aster_forge_db::clock::Clock {
    aster_yggdrasil::runtime::clock::system_clock()
}
