//! Mail outbox runtime component integration.
//!
//! The mail outbox has process lifecycle behavior even though most mail
//! rendering and delivery code remains ordinary business service code. This
//! component drains claimable outbox rows after background task dispatch has
//! stopped and before database handles are closed.

use std::sync::Arc;

use crate::config::RuntimeConfig;
use crate::runtime::MailRuntimeState;
use aster_forge_audit::AuditWriter;
use aster_forge_mail::{MailOutboxStore, MailSender};
use aster_forge_runtime::RuntimeComponentBundleRegistration;
use aster_forge_utils::time::Clock;

/// Minimal runtime resources needed to drain the mail outbox.
#[derive(Clone)]
pub struct MailOutboxRuntimeResources {
    store: MailOutboxStore,
    runtime_config: Arc<RuntimeConfig>,
    mail_sender: Arc<dyn MailSender>,
    audit_writer: Arc<AuditWriter>,
    clock: Arc<dyn Clock>,
}

impl MailOutboxRuntimeResources {
    /// Captures mail outbox resources from product runtime state.
    pub fn from_state<S>(state: &S) -> Self
    where
        S: MailRuntimeState,
    {
        Self {
            store: state.forge_stores().mail_outbox.clone(),
            runtime_config: state.runtime_config().clone(),
            mail_sender: state.mail_sender().clone(),
            audit_writer: state.audit_writer().clone(),
            clock: state.clock().clone(),
        }
    }

    fn dispatch(&self) -> super::outbox::MailDispatch<'_> {
        super::outbox::MailDispatch {
            store: &self.store,
            runtime_config: &self.runtime_config,
            mail_sender: &self.mail_sender,
            audit_writer: &self.audit_writer,
            clock: self.clock.as_ref(),
        }
    }
}

/// Creates the mail outbox runtime component used by the product entrypoint.
///
/// The outbox drain waits for background task dispatch to stop so no new rows
/// are enqueued after draining. Roles that consume tasks additionally wait for
/// the dedicated task-consumer group before draining.
pub fn mail_outbox_component(
    resources: MailOutboxRuntimeResources,
    role: crate::runtime::role::ServeRole,
) -> RuntimeComponentBundleRegistration<
    aster_forge_runtime::ShutdownResourceComponent<MailOutboxRuntimeResources>,
> {
    let dependencies: &'static [&'static str] = if role.consumes_tasks() {
        &[
            aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
            crate::components::TASK_CONSUMERS_COMPONENT,
        ]
    } else {
        &[aster_forge_tasks::BACKGROUND_TASKS_COMPONENT]
    };
    // The outbox rows are shared cluster state; only roles that consume tasks
    // may drain them on shutdown. An api-only process must not claim and send
    // mail as a side effect of stopping, so its drain is a no-op that keeps
    // the component (and the shutdown dependency anchor) registered.
    type MailDrainFuture = std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = std::result::Result<(), aster_forge_runtime::PhaseError>,
                > + Send,
        >,
    >;
    let drain: fn(MailOutboxRuntimeResources) -> MailDrainFuture = if role.consumes_tasks() {
        |resources| Box::pin(drain_mail_outbox_on_shutdown(resources))
    } else {
        |_resources| Box::pin(async { Ok(()) })
    };
    aster_forge_runtime::shutdown_resource_component_after(
        aster_forge_mail::MAIL_OUTBOX_COMPONENT,
        aster_forge_runtime::RuntimeComponentKind::Mail,
        aster_forge_mail::MAIL_OUTBOX_DRAIN_SHUTDOWN_PHASE,
        dependencies,
        resources,
        drain,
    )
}

/// Creates the mail runtime component from product state.
pub fn mail_runtime_component<S>(
    state: &S,
    role: crate::runtime::role::ServeRole,
) -> RuntimeComponentBundleRegistration<
    aster_forge_runtime::ShutdownResourceComponent<MailOutboxRuntimeResources>,
>
where
    S: MailRuntimeState,
{
    mail_outbox_component(MailOutboxRuntimeResources::from_state(state), role)
}

async fn drain_mail_outbox_on_shutdown(
    resources: MailOutboxRuntimeResources,
) -> Result<(), aster_forge_runtime::PhaseError> {
    super::outbox::drain_with(resources.dispatch())
        .await
        .map(|_| ())
        .map_err(aster_forge_runtime::PhaseError::from)
}

#[cfg(test)]
mod tests {
    use super::{MailOutboxRuntimeResources, mail_outbox_component};
    use crate::runtime::role::ServeRole;
    use aster_forge_runtime::RuntimeComponentBundle;

    async fn test_resources() -> MailOutboxRuntimeResources {
        MailOutboxRuntimeResources::from_state(&crate::runtime::test_support::setup_state().await)
    }

    #[tokio::test]
    async fn mail_outbox_component_registers_shutdown_dependency() {
        let resources = test_resources().await;
        let registry = aster_forge_runtime::RuntimeComponentRegistry::configured(|registry| {
            mail_outbox_component(resources, ServeRole::All).register(registry);
        });

        let descriptor = registry
            .descriptor(aster_forge_mail::MAIL_OUTBOX_COMPONENT)
            .expect("mail outbox component should be registered");
        assert_eq!(
            descriptor.kind,
            aster_forge_runtime::RuntimeComponentKind::Mail
        );
        assert_eq!(
            descriptor.dependencies,
            vec![
                aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
                crate::components::TASK_CONSUMERS_COMPONENT
            ]
        );
        assert_eq!(descriptor.shutdown.len(), 1);
        assert_eq!(
            descriptor.shutdown[0].phase_name,
            aster_forge_mail::MAIL_OUTBOX_DRAIN_SHUTDOWN_PHASE
        );
    }

    #[tokio::test]
    async fn api_role_mail_drain_does_not_wait_for_absent_consumers() {
        let resources = test_resources().await;
        let registry = aster_forge_runtime::RuntimeComponentRegistry::configured(|registry| {
            mail_outbox_component(resources, ServeRole::Api).register(registry);
        });

        let descriptor = registry
            .descriptor(aster_forge_mail::MAIL_OUTBOX_COMPONENT)
            .expect("mail outbox component should be registered");
        assert_eq!(
            descriptor.dependencies,
            vec![aster_forge_tasks::BACKGROUND_TASKS_COMPONENT],
            "api role never registers task consumers, so the drain must not depend on them"
        );
    }

    #[tokio::test]
    async fn mail_outbox_shutdown_drains_pending_rows() {
        let state = crate::runtime::test_support::setup_state().await;
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            crate::services::mail::outbox::enqueue(
                &state,
                txn,
                "operator@example.com",
                Some("Operator"),
                crate::services::mail::template::MailTemplatePayload::login_email_code(
                    "operator",
                    "123456",
                    "AsterYggdrasil",
                    "10 minutes",
                ),
            )
            .await
        })
        .await
        .expect("mail outbox drain test row should enqueue");
        let mail_sender = state.mail_sender().clone();

        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(mail_outbox_component(
            MailOutboxRuntimeResources::from_state(&state),
            ServeRole::All,
        ));
        let report = registry.shutdown().await;

        assert!(!report.has_failures());
        assert_eq!(report.phases.len(), 1);
        assert_eq!(
            report.phases[0].name,
            aster_forge_mail::MAIL_OUTBOX_DRAIN_SHUTDOWN_PHASE
        );
        assert_eq!(
            state
                .forge_stores()
                .mail_outbox
                .count_active()
                .await
                .expect("mail outbox drain test count should succeed"),
            0
        );

        let sender = aster_forge_mail::memory_sender_ref(&mail_sender)
            .expect("mail outbox drain test should use memory sender");
        assert_eq!(sender.messages().len(), 1);
        assert_eq!(
            sender
                .last_message()
                .expect("mail outbox drain test message should exist")
                .to
                .address,
            "operator@example.com"
        );
    }
}
