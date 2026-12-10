//! Background work settings: task dispatch, retries and retention, the mail outbox dispatch and
//! the maintenance sweep.

use aster_forge_config::system::{ConfigReadError, SyncConfigSnapshot};
use aster_forge_utils::setting::{Bounded, Bounds, CountBounds};

use crate::config::definitions::{
    BACKGROUND_TASK_DISPATCH_IDLE_MAX_INTERVAL_SECS, BACKGROUND_TASK_DISPATCH_INTERVAL_SECS,
    BACKGROUND_TASK_MAX_ATTEMPTS, BACKGROUND_TASK_MAX_CONCURRENCY,
    MAIL_OUTBOX_DISPATCH_INTERVAL_SECS, MAINTENANCE_CLEANUP_INTERVAL_SECS, Product,
    TASK_LIST_MAX_LIMIT, TASK_RETENTION_HOURS,
};

/// The attempts a background task gets: 1 to `i32::MAX`, the width of the stored counter.
#[derive(Debug)]
pub enum TaskAttemptsBounds {}

impl Bounds for TaskAttemptsBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 0x7fff_ffff;
    const NAME: &'static str = "background task attempts";
}

impl CountBounds for TaskAttemptsBounds {}

/// A value of [`TaskAttemptsBounds`].
pub type TaskAttempts = Bounded<TaskAttemptsBounds>;

/// How long a finished task is kept: 1 hour to 10 years.
#[derive(Debug)]
pub enum TaskRetentionHoursBounds {}

impl Bounds for TaskRetentionHoursBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 10 * 365 * 24;
    const NAME: &'static str = "task retention (hours)";
}

impl CountBounds for TaskRetentionHoursBounds {}

/// A value of [`TaskRetentionHoursBounds`].
pub type TaskRetentionHours = Bounded<TaskRetentionHoursBounds>;

/// The background work settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeOperationsPolicy {
    /// Seconds between task dispatch passes while work is queued.
    pub background_task_dispatch_interval_secs: u64,
    /// The longest wait between dispatch passes while idle, in seconds.
    pub background_task_dispatch_idle_max_interval_secs: u64,
    /// Tasks run at once by one process.
    pub background_task_max_concurrency: usize,
    /// Attempts before a task fails for good.
    pub background_task_max_attempts: i32,
    /// Hours a finished task is kept.
    pub task_retention_hours: i64,
    /// The largest page of the admin task list.
    pub task_list_max_limit: u64,
    /// Seconds between maintenance sweeps.
    pub maintenance_cleanup_interval_secs: u64,
    /// Seconds between mail outbox dispatch passes.
    pub mail_outbox_dispatch_interval_secs: u64,
}

impl RuntimeOperationsPolicy {
    /// The settings the stored values give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            background_task_dispatch_interval_secs: BACKGROUND_TASK_DISPATCH_INTERVAL_SECS
                .read(values)?
                .into(),
            background_task_dispatch_idle_max_interval_secs:
                BACKGROUND_TASK_DISPATCH_IDLE_MAX_INTERVAL_SECS
                    .read(values)?
                    .into(),
            background_task_max_concurrency: BACKGROUND_TASK_MAX_CONCURRENCY.read(values)?.get(),
            background_task_max_attempts: BACKGROUND_TASK_MAX_ATTEMPTS.read(values)?.get(),
            task_retention_hours: TASK_RETENTION_HOURS.read(values)?.get(),
            task_list_max_limit: TASK_LIST_MAX_LIMIT.read(values)?.into(),
            maintenance_cleanup_interval_secs: MAINTENANCE_CLEANUP_INTERVAL_SECS
                .read(values)?
                .into(),
            mail_outbox_dispatch_interval_secs: MAIL_OUTBOX_DISPATCH_INTERVAL_SECS
                .read(values)?
                .into(),
        })
    }
}

#[cfg(test)]
mod tests;
