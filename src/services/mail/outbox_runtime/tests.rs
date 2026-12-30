#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use std::sync::Arc;

use aster_forge_mail::testing::MemoryMailSender;
use aster_forge_mail::{
    MAIL_OUTBOX_COMPONENT, MAIL_OUTBOX_DRAIN_SHUTDOWN_PHASE, MailOutboxHandler, MailOutboxStatus,
    MailSupersede,
};
use aster_forge_runtime::RuntimeComponentRegistry;
use aster_forge_utils::idempotency_key::IdempotencyKey;

use super::{MAIL_OUTBOX_AFTER, mail_runtime_component};
use crate::config::Config;
use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use crate::config::test_support::entry;
use crate::runtime::role::ServeRole;
use crate::runtime::{AppState, test_support};
use crate::services::mail::outbox::{OutboxMailHandler, OutboxMailHandlerParts};
use crate::services::mail::template::MailTemplatePayload;
use crate::services::ops::audit::{self, AuditAction, AuditLogFilters};

async fn state_with_mailbox() -> (AppState, MemoryMailSender) {
    let mailbox = MemoryMailSender::default();
    let state = test_support::setup_state_with_mailbox(
        test_support::connect_in_memory().await,
        Arc::new(Config::default()),
        mailbox.clone(),
    )
    .await;
    (state, mailbox)
}

fn configure_smtp(state: &AppState) {
    let values = state.runtime_config().values();
    values.apply(entry(MAIL_SMTP_HOST.key(), "smtp.example.com"));
    values.apply(entry(MAIL_FROM_ADDRESS.key(), "noreply@example.com"));
}

/// Queues one sign-in code mail in its own transaction and returns the row id.
async fn queue_mail(state: &AppState, key: &str) -> i64 {
    let request = MailTemplatePayload::login_email_code(
        "operator",
        "operator",
        "123456",
        "AsterYggdrasil",
        "10 minutes",
    )
    .outbox_create(
        IdempotencyKey::parse(key).expect("the test key should parse"),
        "operator@example.com",
        Some("Operator"),
        MailSupersede::Never,
    )
    .expect("the outbox request should build");
    let txn = aster_forge_db::transaction::begin_write(state.writer_db())
        .await
        .expect("the test transaction should begin");
    let mut wake = aster_forge_mail::MailOutboxWake::new(state.mail_outbox_wakeup().clone());
    let outcome = state
        .mail_outbox_store()
        .create_in(&txn, request, &mut wake)
        .await
        .expect("the mail should queue");
    aster_forge_db::transaction::commit(txn)
        .await
        .expect("the test transaction should commit");
    aster_forge_db::transaction::TransactionEffects::finish(
        wake,
        aster_forge_db::transaction::TransactionOutcome::Committed,
    )
    .await;
    outcome.entry().id
}

#[tokio::test]
async fn task_consuming_roles_register_the_outbox_after_the_task_groups() {
    let state = test_support::setup_state().await;
    for role in [ServeRole::All, ServeRole::Worker] {
        let mut registry = RuntimeComponentRegistry::new();
        registry.register_bundle(
            mail_runtime_component(&state, role).expect("a task-consuming role runs the outbox"),
        );

        let descriptor = registry
            .descriptor(MAIL_OUTBOX_COMPONENT)
            .expect("the mail outbox component should be registered");
        assert_eq!(descriptor.dependencies, MAIL_OUTBOX_AFTER.to_vec());
        assert!(
            descriptor
                .shutdown
                .iter()
                .any(|phase| phase.phase_name == MAIL_OUTBOX_DRAIN_SHUTDOWN_PHASE),
            "the outbox drains at shutdown"
        );
    }
}

#[tokio::test]
async fn an_api_role_runs_no_mail_outbox() {
    let state = test_support::setup_state().await;
    assert!(mail_runtime_component(&state, ServeRole::Api).is_none());
}

#[tokio::test]
async fn the_dispatcher_pauses_while_smtp_is_not_configured() {
    let (state, _mailbox) = state_with_mailbox().await;
    let handler = OutboxMailHandler::new(OutboxMailHandlerParts {
        runtime_config: Arc::clone(state.runtime_config()),
        system_config: state.system_config().clone(),
        mail_sender: Arc::clone(state.mail_sender()),
        audit_writer: Arc::clone(state.audit_writer()),
        audit_store: state.audit_store().clone(),
        metrics: aster_yggdrasil_metrics::NoopMetrics::arc(),
    });
    assert_eq!(handler.concurrency(), 0);

    configure_smtp(&state);
    assert_eq!(
        handler.concurrency(),
        aster_forge_mail::DEFAULT_MAIL_OUTBOX_CONCURRENCY
    );
}

#[tokio::test]
async fn a_dispatch_pass_sends_queued_mail_and_audits_it() {
    let (state, mailbox) = state_with_mailbox().await;
    configure_smtp(&state);
    let id = queue_mail(&state, "test-login-code-1").await;

    let stats = state
        .mail_outbox()
        .dispatch_pass()
        .await
        .expect("the dispatch pass should run");
    assert_eq!(stats.sent, 1, "{stats:?}");

    let stored = state
        .mail_outbox_store()
        .find(id)
        .await
        .expect("the row should read")
        .expect("the row should exist");
    assert_eq!(stored.status, MailOutboxStatus::Sent);
    let message = mailbox.last_message().expect("one mail should go out");
    assert_eq!(message.to.address, "operator@example.com");
    assert!(message.text_body.contains("123456"));

    let filters = AuditLogFilters {
        action: Some(AuditAction::MailSend.as_str().to_string()),
        ..AuditLogFilters::default()
    };
    let entries = audit::recent(&state, filters, 10)
        .await
        .expect("the audit log should read");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].entity_id, Some(id));
    // The mail entry carries the row's key, linking it to the request entry that queued it,
    // and no request IP of its own.
    let details: serde_json::Value = serde_json::from_str(
        entries[0]
            .details
            .as_deref()
            .expect("the mail entry should have details"),
    )
    .expect("the details should be JSON");
    assert_eq!(details["correlation_id"], "test-login-code-1");
    assert_eq!(entries[0].ip_address, None);
}
