//! Integration tests for audit logging.

#[macro_use]
mod common;

use actix_web::test;
use aster_forge_audit::AuditLogCreate;
use aster_forge_mail::{
    MailDeliveryError, MailMessage, MailOutboxStatus, MailSendResult, MailSendTimeout, MailSender,
    MailSupersede,
};
use aster_forge_utils::idempotency_key::IdempotencyKey;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::config::branding::BRANDING_TITLE;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::mail::template::MailTemplatePayload;
use aster_yggdrasil::services::ops::audit;
use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::Value;
use std::sync::Arc;

fn find_action<'a>(items: &'a [Value], action: &str) -> &'a Value {
    items
        .iter()
        .find(|item| item["action"] == action)
        .unwrap_or_else(|| {
            panic!(
                "audit log should contain {action}, got {:?}",
                items
                    .iter()
                    .map(|item| item["action"].as_str().unwrap_or("<non-string>"))
                    .collect::<Vec<_>>()
            )
        })
}

struct FailingMailSender;

#[async_trait]
impl MailSender for FailingMailSender {
    async fn send(&self, _message: MailMessage) -> MailSendResult<()> {
        Err(MailDeliveryError::TimedOut {
            timeout: MailSendTimeout::DEFAULT,
        })
    }

    fn send_timeout(&self) -> MailSendTimeout {
        MailSendTimeout::DEFAULT
    }
}

/// Queues an activation mail to `audit-mail@example.com` in its own transaction; returns the
/// row id.
async fn queue_activation_mail(state: &AppState, key: &str, token: &str) -> i64 {
    let request =
        MailTemplatePayload::register_activation("alice", "alice", token, "AsterYggdrasil")
            .outbox_create(
                IdempotencyKey::parse(key).expect("the test key should parse"),
                "audit-mail@example.com",
                Some("Audit Mail"),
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

/// The newest audit entry recorded with `action`.
async fn latest_audit_entry(state: &AppState, action: audit::AuditAction) -> audit::AuditLogEntry {
    common::audit_entries(state, action)
        .await
        .into_iter()
        .next()
        .expect("audit log entry should exist")
}

async fn user_id_by_username(state: &AppState, username: &str) -> i64 {
    common::accounts::account_by_identifier(state, username)
        .await
        .unwrap_or_else(|| panic!("test user {username} should exist"))
        .id()
}

/// Records one account audit entry dated `created_at`: the store dates it by `clock`, set to
/// that time for the write and put back afterwards. Returns the entry's id.
#[expect(
    clippy::too_many_arguments,
    reason = "a test fixture naming every column the account audit filters read"
)]
async fn insert_account_audit_entry(
    state: &AppState,
    clock: &ManualClock,
    user_id: i64,
    action: audit::AuditAction,
    entity_type: audit::AuditEntityType,
    entity_id: i64,
    entity_name: &str,
    created_at: chrono::DateTime<Utc>,
) -> i64 {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(clock.clone()))
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the manual clock should read");
    clock.set(created_at);
    let request = AuditLogCreate {
        idempotency_key: IdempotencyKey::parse(&format!(
            "account-audit-test:{user_id}:{entity_name}:{}",
            action.as_str()
        ))
        .expect("the test key should parse"),
        user_id,
        action: action.as_str().to_string(),
        entity_type: entity_type.as_str().to_string(),
        entity_id: Some(entity_id),
        entity_name: Some(entity_name.to_string()),
        details: Some(
            serde_json::json!({
                "entity_name": entity_name,
                "source": "account-audit-test",
            })
            .to_string(),
        ),
        ip_address: Some("127.0.0.1".to_string()),
        user_agent: Some("account-audit-test".to_string()),
    };
    let txn = aster_forge_db::transaction::begin_write(state.writer_db())
        .await
        .expect("the test transaction should begin");
    let id = state
        .audit_store()
        .create_in(&txn, request)
        .await
        .expect("test audit log should insert")
        .entry()
        .id;
    aster_forge_db::transaction::commit(txn)
        .await
        .expect("the test transaction should commit");
    clock.set(now);
    id
}

#[path = "test_audit/query.rs"]
mod query;

#[path = "test_audit/write.rs"]
mod write;
