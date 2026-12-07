use aster_forge_audit::AuditWriter;
use chrono::{DateTime, Utc};

use crate::config::RuntimeConfig;
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit::{self, AuditContext};

const MAIL_ENTITY_NAME: &str = "mail";
const MAX_AUDIT_FIELD_LEN: usize = 1024;

#[derive(Debug, Clone, Copy)]
/// Fields recorded in a mail audit entry. Variable-length strings are
/// truncated before serialization so oversized content cannot bloat the log.
pub struct MailAuditInput<'a> {
    /// Account that triggered the send (requester or affected user).
    pub actor_user_id: i64,
    /// Requester IP at trigger time, when known.
    pub ip_address: Option<&'a str>,
    /// Requester user agent at trigger time, when known.
    pub user_agent: Option<&'a str>,
    /// Recipient address.
    pub to_address: &'a str,
    /// Recipient display name, when the template carried one.
    pub to_name: Option<&'a str>,
    /// Mail template code that produced the message.
    pub template_code: &'a str,
    /// Subject line, when the sender supplied one.
    pub subject: Option<&'a str>,
    /// Outbox row the send/delivery attempt belongs to, when persisted.
    pub outbox_id: Option<i64>,
    /// Delivery attempt number for failure records.
    pub attempt_count: Option<i32>,
    /// Failure detail for delivery-failure records.
    pub error: Option<&'a str>,
}

/// Where mail audit entries go: the buffered audit writer, filtered by the runtime config's
/// recorded actions, dated by `now`. The mail outbox dispatcher holds these without the full
/// runtime state.
#[derive(Clone, Copy)]
pub struct MailAuditTarget<'a> {
    /// The buffered audit writer.
    pub writer: &'a AuditWriter,
    /// The runtime config deciding which actions are recorded.
    pub runtime_config: &'a RuntimeConfig,
    /// When the mail was sent or failed.
    pub now: DateTime<Utc>,
}

impl<'a> MailAuditTarget<'a> {
    /// The target of the runtime state, dated by its clock.
    pub fn from_state(state: &'a impl SharedRuntimeState) -> Self {
        Self {
            writer: state.audit_writer(),
            runtime_config: state.runtime_config(),
            now: state.clock().now(),
        }
    }
}

/// Records a mail-send audit entry.
pub async fn log_send(target: MailAuditTarget<'_>, input: MailAuditInput<'_>) {
    log_mail(target, audit::AuditAction::MailSend, input).await;
}

/// Records a mail-delivery-failure audit entry; `input.error` carries the cause.
pub async fn log_delivery_failed(target: MailAuditTarget<'_>, input: MailAuditInput<'_>) {
    log_mail(target, audit::AuditAction::MailDeliveryFailed, input).await;
}

async fn log_mail(
    target: MailAuditTarget<'_>,
    action: audit::AuditAction,
    input: MailAuditInput<'_>,
) {
    let ctx = AuditContext {
        user_id: input.actor_user_id,
        ip_address: input.ip_address.map(str::to_string),
        user_agent: input.user_agent.map(str::to_string),
    };
    audit::log_with_writer_and_config(
        target.writer,
        target.runtime_config,
        target.now,
        audit::AuditLogInput {
            ctx: &ctx,
            action,
            entity_type: audit::AuditEntityType::Mail,
            entity_id: input.outbox_id,
            entity_name: Some(MAIL_ENTITY_NAME),
        },
        || mail_details(input),
    )
    .await;
}

fn mail_details(input: MailAuditInput<'_>) -> Option<serde_json::Value> {
    let to_name = truncate_audit_field(input.to_name);
    let subject = truncate_audit_field(input.subject);
    let error = truncate_audit_field(input.error);

    audit::details(audit::MailAuditDetails {
        to_address: input.to_address,
        template_code: input.template_code,
        to_name: to_name.as_deref(),
        subject: subject.as_deref(),
        outbox_id: input.outbox_id,
        attempt_count: input.attempt_count,
        error: error.as_deref(),
    })
}

fn truncate_audit_field(value: Option<&str>) -> Option<String> {
    value.map(|raw| raw.chars().take(MAX_AUDIT_FIELD_LEN).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_details_truncates_variable_fields_without_splitting_utf8() {
        let long_value = "界".repeat(MAX_AUDIT_FIELD_LEN + 1);
        let details = mail_details(MailAuditInput {
            actor_user_id: 1,
            ip_address: None,
            user_agent: None,
            to_address: "alice@example.com",
            to_name: Some(&long_value),
            template_code: "smtp_test",
            subject: Some(&long_value),
            outbox_id: None,
            attempt_count: None,
            error: Some(&long_value),
        })
        .expect("mail audit details should serialize");

        assert_eq!(
            details["to_name"]
                .as_str()
                .expect("to_name should be string")
                .chars()
                .count(),
            MAX_AUDIT_FIELD_LEN
        );
        assert_eq!(
            details["subject"]
                .as_str()
                .expect("subject should be string")
                .chars()
                .count(),
            MAX_AUDIT_FIELD_LEN
        );
        assert_eq!(
            details["error"]
                .as_str()
                .expect("error should be string")
                .chars()
                .count(),
            MAX_AUDIT_FIELD_LEN
        );
    }
}
