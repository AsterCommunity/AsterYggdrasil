//! Yggdrasil's background tasks on Forge's task queue (`aster_forge_tasks::TaskQueue`): the
//! kinds and their handlers, the request path's ensure, and the admin task API. Forge owns the
//! table, the claim, leases, retries and retention; the runtime mounts the consumers and the
//! queue's upkeep (`crate::runtime::tasks`).

mod admin;
mod presentation;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod texture_preview;
pub mod types;

pub(crate) use admin::{
    AdminTaskCleanupFilters, AdminTaskListFilters, cancel_task_for_admin_with_audit,
    cleanup_tasks_for_admin, list_tasks_paginated_for_admin, retry_task_for_admin_with_audit,
};
pub use texture_preview::TexturePreview;

/// The lane of Yggdrasil's own kinds. Forge's account purge runs on
/// [`aster_forge_tasks::TaskLaneName::MAINTENANCE`] once the account flows register it (PR4b);
/// the consumers do not declare that lane yet.
pub const FALLBACK: aster_forge_tasks::TaskLaneName =
    aster_forge_tasks::TaskLaneName::new("fallback");
