//! The mail outbox runtime component.
//!
//! Task-consuming roles run Forge's outbox dispatcher as the `mail_outbox` component: it sends
//! due mail while the service runs, stops claiming at shutdown, and drains what is due after
//! the background task components stopped, before the audit and database components. An
//! api-only role registers no mail component: its enqueued mail goes out when a consumer role
//! next polls (a wakeup does not cross processes).

use aster_forge_mail::MailOutboxComponent;

use super::outbox::OutboxMailHandler;
use crate::runtime::AppState;
use crate::runtime::role::ServeRole;

/// The components the mail outbox drains after: the background task groups that may still
/// queue mail as they stop.
const MAIL_OUTBOX_AFTER: &[&str] = &[
    aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
    crate::components::TASK_CONSUMERS_COMPONENT,
];

/// The mail outbox component of `role`: `None` for a role that consumes no tasks.
pub fn mail_runtime_component(
    state: &AppState,
    role: ServeRole,
) -> Option<MailOutboxComponent<OutboxMailHandler>> {
    role.consumes_tasks().then(|| {
        state
            .mail_outbox()
            .component(state.config().worker.consumer_config(), MAIL_OUTBOX_AFTER)
    })
}

#[cfg(test)]
mod tests;
