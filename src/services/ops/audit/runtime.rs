//! Audit runtime component integration.
//!
//! The audit writer is product-owned (AsterDrive model): the runtime state carries an
//! `Arc<aster_forge_audit::AuditWriter>`, and Forge's [`AuditComponent`] starts it, records the
//! product's lifecycle entries and drains it before the database component shuts down.

use std::time::Duration;

use aster_forge_audit::{AuditComponent, AuditLogCreate, ServerLifecycle};
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

use crate::runtime::SharedRuntimeState;

/// How long the writer drains at shutdown, in the component and in `finish_audit`.
pub const AUDIT_DRAIN_TIMEOUT: Duration = aster_forge_audit::DEFAULT_AUDIT_DRAIN_TIMEOUT;

/// The audit runtime component of the product state: starts the writer, records the server
/// start, and at shutdown, after every component in `after` (the mail outbox where the role runs
/// it, so its sent and failed entries come first), records the server shutdown and drains the
/// writer.
pub fn audit_runtime_component<S>(state: &S, after: &'static [&'static str]) -> AuditComponent<S>
where
    S: SharedRuntimeState + Clone + Send + Sync + 'static,
{
    AuditComponent::new(
        state.audit_writer().clone(),
        after,
        state.clone(),
        lifecycle_audit_entry::<S>,
    )
    .drain_timeout(AUDIT_DRAIN_TIMEOUT)
}

/// The product's entry for a server lifecycle event, or `None` when the audit scope leaves the
/// action out.
fn lifecycle_audit_entry<S: SharedRuntimeState>(
    state: &S,
    event: ServerLifecycle,
) -> Option<AuditLogCreate> {
    let action = match event {
        ServerLifecycle::Start => AuditAction::ServerStart,
        ServerLifecycle::Shutdown => AuditAction::ServerShutdown,
    };
    if !super::should_record(state, action) {
        return None;
    }
    super::manager::audit_log_request(
        &super::AuditContext::system(),
        action,
        AuditEntityType::System,
        None,
        Some("server"),
        None,
    )
    .inspect_err(|error| {
        tracing::warn!(
            ?error,
            action = action.as_str(),
            "lifecycle audit key refused"
        );
    })
    .ok()
}

#[cfg(test)]
mod tests;
