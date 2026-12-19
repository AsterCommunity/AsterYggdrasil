//! Background work settings: the task queue's consumers and retention, the mail outbox dispatch and
//! the maintenance sweep.

use aster_forge_config::system::{ConfigReadError, SyncConfigSnapshot};
use aster_forge_tasks::{RetentionDays, UpkeepInterval};
use aster_forge_utils::setting::{Bounded, Bounds, CountBounds, Positive};

use crate::config::definitions::{
    CONFIG_CATEGORY_RUNTIME_MAIL, CONFIG_CATEGORY_RUNTIME_MAINTENANCE,
    CONFIG_CATEGORY_RUNTIME_TASKS, Product,
};

aster_forge_config::define_config_group! {
    /// The background work settings.
    pub group Operations: ConfigGroup<Product>;
    /// Seconds between mail outbox dispatch polls.
    pub const MAIL_OUTBOX_DISPATCH_INTERVAL_SECS: Bounded<Positive> = ("mail_outbox_dispatch_interval_secs", Bounded::new::<5>)
        .i18n("settings_item_mail_outbox_dispatch_interval_secs_label", "settings_item_mail_outbox_dispatch_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_MAIL)
        .described("Seconds between mail outbox dispatch polls");
    /// Days a delivered, failed or superseded mail outbox row is kept; 0 keeps them forever.
    /// Forge's mail outbox upkeep reads it on every run.
    pub const MAIL_OUTBOX_RETENTION_DAYS: RetentionDays = ("mail_outbox_retention_days", RetentionDays::new::<30>)
        .i18n("settings_item_mail_outbox_retention_days_label", "settings_item_mail_outbox_retention_days_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_MAIL)
        .described("Days a delivered, failed or superseded mail outbox row is kept; 0 keeps them forever");
    /// Default interval for project background task dispatch loops.
    pub const BACKGROUND_TASK_DISPATCH_INTERVAL_SECS: Bounded<Positive> = ("background_task_dispatch_interval_secs", Bounded::new::<5>)
        .i18n("settings_item_background_task_dispatch_interval_secs_label", "settings_item_background_task_dispatch_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Default interval for project background task dispatch loops");
    /// Maximum idle backoff interval for background task dispatch loops.
    pub const BACKGROUND_TASK_DISPATCH_IDLE_MAX_INTERVAL_SECS: Bounded<Positive> = ("background_task_dispatch_idle_max_interval_secs", Bounded::new::<60>)
        .i18n("settings_item_background_task_dispatch_idle_max_interval_secs_label", "settings_item_background_task_dispatch_idle_max_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Maximum idle backoff interval for background task dispatch loops");
    /// How many background tasks of a lane run at once: at most this many in each process, and
    /// at most this many across the cluster (the lane's claim counts the running tasks under its
    /// lock), as earlier releases ran them.
    pub const BACKGROUND_TASK_MAX_CONCURRENCY: Bounded<TaskConcurrencyBounds> = ("background_task_max_concurrency", Bounded::new::<4>)
        .i18n("settings_item_background_task_max_concurrency_label", "settings_item_background_task_max_concurrency_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Maximum number of background tasks run at once, in each process and across the cluster");
    /// Days a finished background task is kept; 0 keeps them forever. Forge's task queue
    /// upkeep reads it on every run.
    pub const TASK_RETENTION_DAYS: RetentionDays = ("task_retention_days", RetentionDays::new::<1>)
        .i18n("settings_item_task_retention_days_label", "settings_item_task_retention_days_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Days a finished background task is kept; 0 keeps them forever");
    /// Maximum page size accepted by background task list APIs.
    pub const TASK_LIST_MAX_LIMIT: Bounded<Positive> = ("task_list_max_limit", Bounded::new::<100>)
        .i18n("settings_item_task_list_max_limit_label", "settings_item_task_list_max_limit_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Maximum page size accepted by background task list APIs");
    /// Default interval for project maintenance cleanup loops, and the interval of every Forge
    /// domain's upkeep (60 seconds to one day).
    pub const MAINTENANCE_CLEANUP_INTERVAL_SECS: UpkeepInterval = ("maintenance_cleanup_interval_secs", UpkeepInterval::secs::<3600>)
        .i18n("settings_item_maintenance_cleanup_interval_secs_label", "settings_item_maintenance_cleanup_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_MAINTENANCE)
        .described("Seconds between maintenance runs, 60 to 86400; also the interval of every Forge upkeep task");
}

/// The background tasks of one lane that run at once: 1 to 64, like Forge's password-hash
/// concurrency. The bounded range also keeps the stored value readable as `usize` on 32-bit
/// targets, where the unbounded `Positive` range does not fit.
#[derive(Debug)]
pub enum TaskConcurrencyBounds {}

impl Bounds for TaskConcurrencyBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 64;
    const NAME: &'static str = "background task concurrency";
}

impl CountBounds for TaskConcurrencyBounds {}

/// The background work settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeOperationsPolicy {
    /// Seconds between task dispatch passes while work is queued.
    pub background_task_dispatch_interval_secs: u64,
    /// The longest wait between dispatch passes while idle, in seconds.
    pub background_task_dispatch_idle_max_interval_secs: u64,
    /// Tasks of a lane run at once, in each process and across the cluster.
    pub background_task_max_concurrency: usize,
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
