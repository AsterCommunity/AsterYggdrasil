//! Background task processing lease bindings.
//!
//! Forge owns the in-memory lease guard and execution context. Yggdrasil keeps only the narrow
//! classification helpers that read the structured `TaskInterruption` preserved when those
//! `TaskCoreError` values are mapped into `AsterError`.

use chrono::{DateTime, Utc};

use crate::errors::{AsterError, TaskInterruption};
use aster_forge_tasks::TaskLease;

use super::{TASK_HEARTBEAT_INTERVAL_SECS, TASK_PROCESSING_STALE_SECS};

pub(super) fn task_lease_lost(lease: TaskLease) -> AsterError {
    AsterError::from(aster_forge_tasks::TaskCoreError::LeaseLost {
        task_id: lease.task_id,
        processing_token: lease.processing_token,
    })
}

pub(super) fn is_task_lease_lost(error: &AsterError) -> bool {
    error.task_interruption() == Some(TaskInterruption::LeaseLost)
}

pub(super) fn is_task_lease_renewal_timed_out(error: &AsterError) -> bool {
    error.task_interruption() == Some(TaskInterruption::LeaseRenewalTimedOut)
}

pub(super) fn is_task_worker_shutdown_requested(error: &AsterError) -> bool {
    error.task_interruption() == Some(TaskInterruption::WorkerShutdownRequested)
}

pub(super) fn task_lease_renewal_timeout() -> std::time::Duration {
    aster_forge_tasks::task_lease_renewal_timeout(
        TASK_PROCESSING_STALE_SECS,
        TASK_HEARTBEAT_INTERVAL_SECS,
    )
}

pub(super) fn task_lease_expires_at(now: DateTime<Utc>) -> DateTime<Utc> {
    aster_forge_tasks::task_lease_expires_at(now, TASK_PROCESSING_STALE_SECS)
}
