//! Mail outbox dispatch service.

use std::sync::Arc;

use aster_forge_audit::AuditWriter;
use aster_forge_db::transaction::InTransaction;
use aster_forge_mail::{MailOutboxCreate, MailOutboxDelivery, MailOutboxEntry, MailOutboxStore};
use aster_forge_utils::idempotency_key::IdempotencyKey;
use aster_forge_utils::time::Clock;
use aster_yggdrasil_model::types::mail::MailTemplate;

use super::template::MailTemplatePayload;
use super::{audit as mail_audit, template};
use crate::config::RuntimeConfig;
use crate::errors::{AsterError, Result};
use crate::runtime::{DatabaseRuntimeState, MailRuntimeState};
use aster_forge_mail::{
    DispatchStats, MailOutboxDispatchConfig, MailOutboxRetryPolicy, MailSender,
};

const MAIL_OUTBOX_BATCH_SIZE: u64 = 20;
const MAIL_OUTBOX_MAX_ATTEMPTS: i32 = 6;
const MAIL_OUTBOX_DRAIN_MAX_ROUNDS: usize = 32;
const MAIL_OUTBOX_DISPATCH_CONFIG: MailOutboxDispatchConfig = MailOutboxDispatchConfig::new(
    MAIL_OUTBOX_BATCH_SIZE,
    MAIL_OUTBOX_DRAIN_MAX_ROUNDS,
    MailOutboxRetryPolicy::new(
        MAIL_OUTBOX_MAX_ATTEMPTS,
        aster_forge_mail::DEFAULT_ERROR_MAX_LEN,
    ),
);

/// Queues a mail outbox row for `to_address` in the caller's transaction, with the
/// rendered-later template payload, so the mail cannot outlive the business change that
/// triggered it. Delivery is deferred to [`dispatch_due`]; the row is due immediately.
pub async fn enqueue(
    state: &impl DatabaseRuntimeState,
    txn: &impl InTransaction,
    to_address: &str,
    to_name: Option<&str>,
    payload: MailTemplatePayload,
) -> Result<MailOutboxEntry> {
    let now = state.clock().now();
    let template = payload.template();
    tracing::debug!(
        template_code = template.as_str(),
        has_to_name = to_name.is_some(),
        "enqueueing mail outbox row"
    );
    // One key per queued mail, minted with it: a retry of this create inside the transaction
    // stores the mail once.
    let idempotency_key = IdempotencyKey::parse(&format!(
        "mail:{}:{}",
        template.as_str(),
        uuid::Uuid::new_v4().as_hyphenated()
    ))
    .map_err(|error| AsterError::internal_error(format!("mail idempotency key: {error}")))?;
    let row = state
        .forge_stores()
        .mail_outbox
        .create_in(
            txn,
            MailOutboxCreate {
                idempotency_key,
                template_code: template.code(),
                to_address: to_address.to_string(),
                to_name: to_name.map(str::to_string),
                payload_json: payload.to_stored()?,
                next_attempt_at: now,
                now,
            },
        )
        .await?
        .into_entry();
    tracing::debug!(
        mail_outbox_id = row.id,
        template_code = template.as_str(),
        "enqueued mail outbox row"
    );
    Ok(row)
}

/// The dependencies of one dispatch pass: the outbox store, the runtime config, the sender,
/// and where the send and failure audit entries go.
#[derive(Clone, Copy)]
pub struct MailDispatch<'a> {
    /// The mail outbox store.
    pub store: &'a MailOutboxStore,
    /// Runtime config for rendering and SMTP settings.
    pub runtime_config: &'a Arc<RuntimeConfig>,
    /// The mail sender.
    pub mail_sender: &'a Arc<dyn MailSender>,
    /// The audit writer for send and failure entries.
    pub audit_writer: &'a AuditWriter,
    /// The clock dating the audit entries.
    pub clock: &'a dyn Clock,
}

impl<'a> MailDispatch<'a> {
    /// The dispatch dependencies of the runtime state.
    pub fn from_state(state: &'a impl MailRuntimeState) -> Self {
        Self {
            store: &state.forge_stores().mail_outbox,
            runtime_config: state.runtime_config(),
            mail_sender: state.mail_sender(),
            audit_writer: state.audit_writer(),
            clock: state.clock().as_ref(),
        }
    }
}

/// Dispatches one batch of due outbox rows (up to 20) through the runtime's
/// mail sender, writing send/delivery-failure audit entries per row.
pub async fn dispatch_due(state: &impl MailRuntimeState) -> Result<DispatchStats> {
    dispatch_due_with(MailDispatch::from_state(state)).await
}

/// [`dispatch_due`] against explicit dependencies. Retries up to 6 attempts; a processing row
/// is taken over only after its claimant's send window passed.
pub async fn dispatch_due_with(dispatch: MailDispatch<'_>) -> Result<DispatchStats> {
    let runtime_config = dispatch.runtime_config;
    let audit_target = || mail_audit::MailAuditTarget {
        writer: dispatch.audit_writer,
        runtime_config,
        now: dispatch.clock.now(),
    };
    dispatch
        .store
        .dispatch_due(
            &MAIL_OUTBOX_DISPATCH_CONFIG,
            dispatch.mail_sender,
            |delivery| async move { deliver_one(runtime_config, delivery).await },
            |context, attempt_count, subject| async move {
                mail_audit::log_send(
                    audit_target(),
                    mail_audit::MailAuditInput {
                        actor_user_id: 0,
                        ip_address: None,
                        user_agent: None,
                        to_address: &context.to_address,
                        to_name: context.to_name.as_deref(),
                        template_code: &context.template_code,
                        subject: Some(&subject),
                        outbox_id: Some(context.id),
                        attempt_count: Some(attempt_count),
                        error: None,
                    },
                )
                .await;
            },
            |context, attempt_count, error_message| async move {
                mail_audit::log_delivery_failed(
                    audit_target(),
                    mail_audit::MailAuditInput {
                        actor_user_id: 0,
                        ip_address: None,
                        user_agent: None,
                        to_address: &context.to_address,
                        to_name: context.to_name.as_deref(),
                        template_code: &context.template_code,
                        subject: None,
                        outbox_id: Some(context.id),
                        attempt_count: Some(attempt_count),
                        error: Some(&error_message),
                    },
                )
                .await;
            },
        )
        .await
}

/// Repeatedly dispatches due rows until the outbox is empty or the round cap
/// (32 rounds) is reached; used on startup and shutdown to flush the queue.
pub async fn drain(state: &impl MailRuntimeState) -> Result<DispatchStats> {
    drain_with(MailDispatch::from_state(state)).await
}

/// [`drain`] against explicit dependencies.
pub async fn drain_with(dispatch: MailDispatch<'_>) -> Result<DispatchStats> {
    aster_forge_mail::drain_mail_outbox(&MAIL_OUTBOX_DISPATCH_CONFIG, || async move {
        dispatch_due_with(dispatch).await
    })
    .await
}

async fn deliver_one(
    runtime_config: &RuntimeConfig,
    delivery: MailOutboxDelivery<MailOutboxEntry>,
) -> Result<()> {
    let row = delivery.row();
    let (id, template_code) = (row.id, row.template_code.clone());
    let template = MailTemplate::from_code(&template_code).ok_or_else(|| {
        AsterError::internal_error(format!(
            "mail outbox row {id} has a template this product does not send"
        ))
    })?;
    let rendered = template::render(runtime_config, template, &row.payload_json)?;
    tracing::debug!(
        mail_outbox_id = id,
        template_code = template.as_str(),
        "delivering one mail outbox row"
    );
    let settings = crate::config::mail::runtime_mail_settings(runtime_config);
    delivery
        .send(&settings, rendered)
        .await
        .map_err(super::sender::map_mail_delivery_error)?;
    tracing::debug!(
        mail_outbox_id = id,
        template_code = template.as_str(),
        "delivered one mail outbox row"
    );
    Ok(())
}
