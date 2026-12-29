//! The mail outbox: the product's side of Forge's outbox dispatcher.
//!
//! Business code queues a mail in its own transaction with
//! [`MailTemplatePayload::outbox_create`] and `MailOutboxStore::create_in`, passing the
//! transaction's [`aster_forge_mail::MailOutboxWake`]: Forge arms it when the row is written
//! and notifies the dispatcher at the transaction boundary, only for a commit that may have
//! happened. Forge's [`MailOutboxConsumer`] claims due rows and hands each to
//! [`OutboxMailHandler`], which renders the template, sends it, and records the sent and failed
//! audits.

use std::sync::Arc;
use std::time::Duration;

use aster_forge_audit::{AuditLogStore, AuditWriter};
use aster_forge_config::system::SystemConfigStore;
use aster_forge_mail::{
    MailOutboxConsumer, MailOutboxCreate, MailOutboxDelivery, MailOutboxDispatchConfig,
    MailOutboxDispatchConfigError, MailOutboxDispatchContext, MailOutboxEntry, MailOutboxHandler,
    MailOutboxRetryPolicy, MailOutboxRetryPolicyError, MailOutboxStore, MailSender, MailSupersede,
};
use aster_forge_utils::idempotency_key::IdempotencyKey;

use super::template::MailTemplatePayload;
use super::{audit as mail_audit, sender, template};
use crate::config::RuntimeConfig;
use crate::config::mail::MailTemplate;
use crate::errors::{AsterError, Result};
use crate::runtime::{AuditRuntimeState, RuntimeConfigRuntimeState};
use aster_yggdrasil_metrics::SharedMetricsRecorder;

const MAIL_OUTBOX_BATCH_SIZE: u64 = 20;
const MAIL_OUTBOX_MAX_ATTEMPTS: i32 = 6;
const MAIL_OUTBOX_DRAIN_MAX_ROUNDS: usize = 32;

/// The outbox's dispatch rules: 20 rows a pass, 32 passes at most when draining at shutdown,
/// and 6 attempts before a mail fails for good.
pub const MAIL_OUTBOX_DISPATCH_CONFIG: MailOutboxDispatchConfig = {
    let retry = match MailOutboxRetryPolicy::new(
        MAIL_OUTBOX_MAX_ATTEMPTS,
        aster_forge_mail::DEFAULT_ERROR_MAX_LEN,
    ) {
        Ok(policy) => policy,
        Err(MailOutboxRetryPolicyError::NoAttempts) => {
            panic!("MAIL_OUTBOX_MAX_ATTEMPTS must allow at least one delivery attempt")
        }
        Err(MailOutboxRetryPolicyError::NoErrorLength) => {
            panic!("DEFAULT_ERROR_MAX_LEN must retain delivery errors")
        }
    };
    match MailOutboxDispatchConfig::new(MAIL_OUTBOX_BATCH_SIZE, MAIL_OUTBOX_DRAIN_MAX_ROUNDS, retry)
    {
        Ok(config) => config,
        Err(MailOutboxDispatchConfigError::ZeroBatchSize) => {
            panic!("MAIL_OUTBOX_BATCH_SIZE must be positive")
        }
        Err(MailOutboxDispatchConfigError::ZeroDrainRounds) => {
            panic!("MAIL_OUTBOX_DRAIN_MAX_ROUNDS must be positive")
        }
        Err(MailOutboxDispatchConfigError::MarkSentRetriesTooLong { .. }) => {
            panic!("mail outbox retry delays exceed the takeover budget")
        }
    }
};

/// The product's mail outbox dispatcher.
pub type MailOutbox = MailOutboxConsumer<OutboxMailHandler>;

impl MailTemplatePayload {
    /// The outbox request queueing this mail to `to_address`, once per `idempotency_key`.
    ///
    /// # Errors
    /// Returns an internal error when the payload does not serialize.
    pub fn outbox_create(
        &self,
        idempotency_key: IdempotencyKey,
        to_address: &str,
        to_name: Option<&str>,
        supersede: MailSupersede,
    ) -> Result<MailOutboxCreate> {
        Ok(MailOutboxCreate {
            // The store validates the key at create_in; it travels as text now.
            idempotency_key: idempotency_key.into_string(),
            template_code: self.template().code(),
            to_address: to_address.to_string(),
            to_name: to_name.map(str::to_string),
            payload_json: self.to_stored()?,
            supersede,
        })
    }
}

/// The product's mail outbox dispatcher over `store`, delivering through `handler`.
pub fn mail_outbox(store: MailOutboxStore, handler: OutboxMailHandler) -> MailOutbox {
    MailOutboxConsumer::new(store, MAIL_OUTBOX_DISPATCH_CONFIG, handler)
}

/// What the dispatcher needs from the runtime: the settings (templates, SMTP), the sender, and
/// the audit writer for the sent and failed records. It holds these parts, not the whole state,
/// because the state holds the dispatcher.
#[derive(Clone)]
pub struct OutboxMailHandler {
    runtime_config: Arc<RuntimeConfig>,
    system_config: SystemConfigStore,
    mail_sender: Arc<dyn MailSender>,
    audit_writer: Arc<AuditWriter>,
    audit_store: AuditLogStore,
    metrics: SharedMetricsRecorder,
}

/// The runtime parts an [`OutboxMailHandler`] is built from.
pub struct OutboxMailHandlerParts {
    /// The runtime settings: mail templates and SMTP settings are read per delivery.
    pub runtime_config: Arc<RuntimeConfig>,
    /// The settings store the runtime settings cache.
    pub system_config: SystemConfigStore,
    /// The sender every delivery goes through.
    pub mail_sender: Arc<dyn MailSender>,
    /// The audit writer recording sent and failed mails.
    pub audit_writer: Arc<AuditWriter>,
    /// The audit store the writer writes to.
    pub audit_store: AuditLogStore,
    /// Product metrics recorder for external delivery operations.
    pub metrics: SharedMetricsRecorder,
}

impl OutboxMailHandler {
    /// The handler over `parts`.
    #[must_use]
    pub fn new(parts: OutboxMailHandlerParts) -> Self {
        Self {
            runtime_config: parts.runtime_config,
            system_config: parts.system_config,
            mail_sender: parts.mail_sender,
            audit_writer: parts.audit_writer,
            audit_store: parts.audit_store,
            metrics: parts.metrics,
        }
    }

    fn audit_input<'a>(
        context: &'a MailOutboxDispatchContext,
        attempt_count: i32,
        subject: Option<&'a str>,
        error: Option<&'a str>,
    ) -> mail_audit::MailAuditInput<'a> {
        mail_audit::MailAuditInput {
            actor_user_id: 0,
            ip_address: None,
            user_agent: None,
            to_address: &context.to_address,
            to_name: context.to_name.as_deref(),
            template_code: &context.template_code,
            subject,
            outbox_id: Some(context.id),
            attempt_count: Some(attempt_count),
            error,
            correlation_id: Some(context.idempotency_key.as_str()),
        }
    }
}

impl RuntimeConfigRuntimeState for OutboxMailHandler {
    fn runtime_config(&self) -> &Arc<RuntimeConfig> {
        &self.runtime_config
    }

    fn system_config(&self) -> &SystemConfigStore {
        &self.system_config
    }
}

impl AuditRuntimeState for OutboxMailHandler {
    fn audit_writer(&self) -> &Arc<AuditWriter> {
        &self.audit_writer
    }

    fn audit_store(&self) -> &AuditLogStore {
        &self.audit_store
    }
}

impl MailOutboxHandler for OutboxMailHandler {
    type Error = AsterError;

    fn sender(&self) -> Arc<dyn MailSender> {
        Arc::clone(&self.mail_sender)
    }

    async fn deliver(
        &self,
        delivery: MailOutboxDelivery<MailOutboxEntry>,
    ) -> std::result::Result<(), AsterError> {
        let row = delivery.row();
        let template = MailTemplate::from_code(&row.template_code).ok_or_else(|| {
            AsterError::internal_error(format!(
                "mail outbox row {} names an unknown template {}",
                row.id, row.template_code
            ))
        })?;
        let rendered = template::render(&self.runtime_config, template, &row.payload_json)?;
        let outbox_id = row.id;
        let template_code = row.template_code.clone();
        tracing::debug!(
            mail_outbox_id = outbox_id,
            template_code = %template_code,
            "delivering one mail outbox row"
        );
        let settings = self.runtime_config.mail_settings();
        let started = std::time::Instant::now();
        let result = delivery.send(settings.sender(), rendered).await;
        self.metrics.record_external_operation(
            "smtp",
            "outbox_deliver",
            if result.is_ok() { "success" } else { "failure" },
            started.elapsed().as_secs_f64(),
        );
        match result {
            Ok(()) => {
                tracing::debug!(
                    mail_outbox_id = outbox_id,
                    template_code = %template_code,
                    outcome = "sent",
                    "mail outbox delivery completed"
                );
                Ok(())
            }
            Err(error) => {
                let error = sender::map_mail_delivery_error(error);
                tracing::debug!(
                    mail_outbox_id = outbox_id,
                    template_code = %template_code,
                    outcome = "failed",
                    error = %error,
                    "mail outbox delivery failed"
                );
                Err(error)
            }
        }
    }

    /// Paused while the SMTP settings cannot deliver, so queued mail waits for them instead of
    /// spending its attempts; the dispatcher asks again on every claim and idle wait.
    fn concurrency(&self) -> usize {
        if self.runtime_config.mail_settings().is_ready_for_delivery() {
            aster_forge_mail::DEFAULT_MAIL_OUTBOX_CONCURRENCY
        } else {
            0
        }
    }

    /// The operator's `mail_outbox_dispatch_interval_secs`: how long the dispatcher waits
    /// before looking for due mail when nothing woke it (a retry coming due, mail queued by
    /// another process).
    fn poll_interval(&self) -> Duration {
        Duration::from_secs(
            self.runtime_config
                .operations()
                .mail_outbox_dispatch_interval_secs,
        )
    }

    /// No idle backoff beyond the operator's interval: mail queued by an api-only process has no
    /// wakeup here, and waits at most that interval.
    fn idle_max_interval(&self) -> Duration {
        self.poll_interval()
    }

    async fn on_sent(
        &self,
        context: MailOutboxDispatchContext,
        attempt_count: i32,
        subject: String,
    ) {
        mail_audit::log_send(
            self,
            Self::audit_input(&context, attempt_count, Some(&subject), None),
        )
        .await;
    }

    async fn on_failed(
        &self,
        context: MailOutboxDispatchContext,
        attempt_count: i32,
        error_message: String,
    ) {
        mail_audit::log_delivery_failed(
            self,
            Self::audit_input(&context, attempt_count, None, Some(&error_message)),
        )
        .await;
    }
}
