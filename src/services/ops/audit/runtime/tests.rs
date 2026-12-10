use aster_forge_audit::{
    AUDIT_COMPONENT, AUDIT_WRITER_DRAIN_PHASE, SERVER_SHUTDOWN_AUDIT_PHASE,
    SERVER_START_AUDIT_PHASE, ServerLifecycle,
};
use aster_forge_runtime::RuntimeComponentRegistry;
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

use super::{audit_runtime_component, lifecycle_audit_entry};
use crate::config::definitions::AUDIT_LOG_ENABLED;
use crate::config::test_support::entry;
use crate::runtime::test_support;

#[tokio::test]
async fn audit_component_registers_lifecycle_phases_after_the_mail_outbox() {
    let state = test_support::setup_state().await;
    let mut registry = RuntimeComponentRegistry::new();
    registry.register_bundle(audit_runtime_component(
        &state,
        &[aster_forge_mail::MAIL_OUTBOX_COMPONENT],
    ));

    let descriptor = registry
        .descriptor(AUDIT_COMPONENT)
        .expect("the audit component should be registered");
    assert!(
        descriptor
            .startup
            .iter()
            .any(|phase| phase.phase_name == SERVER_START_AUDIT_PHASE)
    );
    let shutdown: Vec<_> = descriptor
        .shutdown
        .iter()
        .map(|phase| phase.phase_name)
        .collect();
    assert!(shutdown.contains(&SERVER_SHUTDOWN_AUDIT_PHASE));
    assert!(shutdown.contains(&AUDIT_WRITER_DRAIN_PHASE));
    assert!(
        descriptor
            .dependencies
            .contains(&aster_forge_mail::MAIL_OUTBOX_COMPONENT)
    );
}

#[tokio::test]
async fn lifecycle_entries_name_the_server_events() {
    let state = test_support::setup_state().await;
    for (event, action) in [
        (ServerLifecycle::Start, AuditAction::ServerStart),
        (ServerLifecycle::Shutdown, AuditAction::ServerShutdown),
    ] {
        let entry = lifecycle_audit_entry(&state, event).expect("the default scope records it");
        assert_eq!(entry.action, action.as_str());
        assert_eq!(entry.entity_type, AuditEntityType::System.as_str());
        assert_eq!(entry.user_id, 0);
    }
}

#[tokio::test]
async fn lifecycle_entries_follow_the_audit_switch() {
    let state = test_support::setup_state().await;
    state
        .runtime_config()
        .values()
        .apply(entry(AUDIT_LOG_ENABLED.key(), "false"));

    assert!(lifecycle_audit_entry(&state, ServerLifecycle::Start).is_none());
    assert!(lifecycle_audit_entry(&state, ServerLifecycle::Shutdown).is_none());
}
