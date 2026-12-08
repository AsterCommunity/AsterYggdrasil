//! Reading the process clock through Forge's lock-aware [`Clock`] (AF #404).
//!
//! The process builds one [`Clock`] at startup over `SystemClock` (a `ManualClock` in tests),
//! hands a clone to the Forge stores (`ForgeReady::with_clock`) and keeps one in the runtime
//! state for the product's own readings, so the whole process reads one source.
//!
//! A reading taken after a row lock is `clock.now(&locked)?`, with the lock's witness. Every
//! other reading goes through one of the functions below, whose name and documentation say why
//! no lock precedes it; a site belongs to the class it calls, or it takes a witness instead.
//! Reading a `TimeSource` directly is refused by the shared clippy contract.

pub use aster_forge_db::clock::{Clock, WaitBound};
use chrono::{DateTime, Utc};

use crate::errors::Result;

/// A reading that dates nothing a lock could make stale: the filter of a read query, a value
/// that leaves the database (a response or display time, a claim in a token a peer checks, a
/// cache entry's own expiry) or a diagnostic. Plain reads never wait for row locks.
///
/// # Errors
///
/// The clock read a time no database stores.
pub fn read_time(clock: &Clock) -> Result<DateTime<Utc>> {
    Ok(clock.now_unlocked(WaitBound::NoLock)?)
}

/// The start of a write that takes no row lock before it: it dates rows it inserts, or rows it
/// updates or deletes by key, and no comparison with the reading decides whether the write is
/// allowed. Anything the write waits for only makes the stored time slightly older than its
/// commit. A write whose condition compares stored times with the reading (an expiry, a
/// cooldown) locks first and reads `clock.now(&locked)` instead.
///
/// # Errors
///
/// The clock read a time no database stores.
pub fn unlocked_write_time(clock: &Clock) -> Result<DateTime<Utc>> {
    Ok(clock.now_unlocked(WaitBound::NoLock)?)
}

/// A write fenced by a lease token (a background task's processing token): one statement, or a
/// read and one statement, whose condition is the token, never a stored time. It may wait for a
/// transaction of `kind` holding the row, and the fence then decides it; the reading is older
/// than the write by at most that wait, so a lease renewed from it ends earlier, never later.
///
/// # Errors
///
/// The clock read a time no database stores.
pub fn fenced_write_time(clock: &Clock, kind: &'static str) -> Result<DateTime<Utc>> {
    Ok(clock.now_unlocked(WaitBound::RowLocksOf(kind))?)
}

/// A single-use consumption decided by a compare-and-swap: a plain read checks the expiry with
/// the reading, and the only statement after it that may wait is the swap itself, which waits
/// for a concurrent consumption of the same row (`kind`) and then loses to it unless it rolls
/// back. The reading is older than the swap by at most that wait.
///
/// # Errors
///
/// The clock read a time no database stores.
pub fn consumption_time(clock: &Clock, kind: &'static str) -> Result<DateTime<Utc>> {
    Ok(clock.now_unlocked(WaitBound::RowLocksOf(kind))?)
}

/// A cleanup that deletes or retires rows expired by the reading while transactions of `kind`
/// may hold locks on them: a statement waiting for one of those transactions only affects
/// fewer rows, since the reading is older than the moment it runs.
///
/// # Errors
///
/// The clock read a time no database stores.
pub fn cleanup_time(clock: &Clock, kind: &'static str) -> Result<DateTime<Utc>> {
    Ok(clock.now_unlocked(WaitBound::RowLocksOf(kind))?)
}
