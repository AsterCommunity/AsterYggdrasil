//! Mail delivery service.

use std::sync::Arc;

use crate::config::RuntimeConfig;
use crate::config::{mail, site_url};
use crate::errors::{AsterError, Result};
use crate::runtime::MailRuntimeState;
use aster_forge_mail::{MailDeliveryError, MailRecipient, MailSender, RenderedMail};

/// SMTP sender that re-reads mail settings from the runtime config on every
/// use, so config changes apply without rebuilding the sender.
pub fn runtime_sender(runtime_config: Arc<RuntimeConfig>) -> Arc<dyn MailSender> {
    aster_forge_mail::smtp_sender(
        move || mail::runtime_mail_settings(&runtime_config),
        aster_forge_mail::MailSendTimeout::DEFAULT,
    )
}

/// Sends an already-rendered message through the runtime's mail sender.
pub async fn send_rendered(
    state: &impl MailRuntimeState,
    to: MailRecipient,
    rendered: RenderedMail,
) -> Result<()> {
    send_rendered_with(state.runtime_config(), state.mail_sender(), to, rendered).await
}

/// [`send_rendered`] against explicit config/sender dependencies; maps
/// delivery errors onto the app error taxonomy (not configured, invalid
/// message, config, delivery, internal).
pub async fn send_rendered_with(
    runtime_config: &RuntimeConfig,
    mail_sender: &Arc<dyn MailSender>,
    to: MailRecipient,
    rendered: RenderedMail,
) -> Result<()> {
    let settings = mail::runtime_mail_settings(runtime_config);
    aster_forge_mail::send_rendered_with(mail_sender, &settings, to, rendered)
        .await
        .map_err(map_mail_delivery_error)
}

/// Sends the SMTP connectivity test email reporting the trigger, UTC
/// timestamp, and configured public site URL; bypasses the outbox.
pub async fn send_test_email(
    state: &impl MailRuntimeState,
    email: &str,
    triggered_by: Option<&str>,
) -> Result<()> {
    // Shown in the test mail only.
    let timestamp = crate::runtime::clock::read_time(state.clock())?.to_rfc3339();
    let site_url = site_url::public_site_url(state.runtime_config())
        .unwrap_or_else(|| "(not configured)".to_string());
    let triggered_by = triggered_by.unwrap_or("admin");
    tracing::debug!(
        to = %email,
        triggered_by = %triggered_by,
        "mail: building test email"
    );

    send_rendered(
        state,
        MailRecipient {
            address: email.to_string(),
            display_name: None,
        },
        RenderedMail {
            subject: "AsterYggdrasil SMTP test".to_string(),
            text_body: format!(
                "This is a test email from AsterYggdrasil.\n\nTriggered by: {triggered_by}\nSent at (UTC): {timestamp}\nPublic site URL: {site_url}\n\nIf you received this email, your SMTP settings are working."
            ),
            html_body: format!(
                "<p>This is a test email from AsterYggdrasil.</p><p><strong>Triggered by:</strong> {triggered_by}<br /><strong>Sent at (UTC):</strong> {timestamp}<br /><strong>Public site URL:</strong> {site_url}</p><p>If you received this email, your SMTP settings are working.</p>"
            ),
        },
    )
    .await
}

/// Generates a fresh `cv_`-prefixed verification token; only its SHA-256
/// hash is ever stored server-side.
pub fn build_verification_token() -> String {
    format!("cv_{}", aster_forge_utils::id::new_short_token())
}

pub(super) fn map_mail_delivery_error(error: MailDeliveryError) -> AsterError {
    // `Display` is fixed text (kind, role, reply code), never the server's reply or content.
    let message = error.to_string();
    match error {
        MailDeliveryError::NotConfigured(_) => AsterError::mail_not_configured(message),
        MailDeliveryError::InvalidAddress { .. } | MailDeliveryError::Message(_) => {
            AsterError::validation_error(message)
        }
        MailDeliveryError::Smtp(_) | MailDeliveryError::TimedOut { .. } => {
            AsterError::mail_delivery_failed(message)
        }
        MailDeliveryError::Tls(_) => AsterError::config_error(message),
        MailDeliveryError::ClaimEnded | MailDeliveryError::NotSent => {
            AsterError::internal_error(message)
        }
    }
}
