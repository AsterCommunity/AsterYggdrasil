//! Mail delivery service.

use aster_forge_db::clock::WaitBound;
use std::sync::Arc;

use crate::config::RuntimeConfig;
use crate::config::site_url;
use crate::errors::{AsterError, Result};
use crate::runtime::MailRuntimeState;
use aster_forge_mail::{
    MailDeliveryError, MailRecipient, MailSendTimeout, MailSender, RenderedMail,
};
use aster_yggdrasil_migration::secrets::SecretKeys;

/// SMTP sender that re-reads mail settings from the runtime config on every
/// use, so config changes apply without rebuilding the sender. The SMTP password is opened here,
/// where Forge builds the transport from these settings, and nowhere else; one that does not open
/// (startup refuses a wrong `secrets.master_key`, so only a damaged row) leaves the password unset,
/// which Forge refuses to send with while a username is set.
pub fn runtime_sender(runtime_config: Arc<RuntimeConfig>, keys: SecretKeys) -> Arc<dyn MailSender> {
    aster_forge_mail::smtp_sender(
        move || {
            let settings = runtime_config.mail_settings();
            settings.open(&keys).unwrap_or_else(|error| {
                tracing::warn!(%error, "the SMTP password did not open; sending without it");
                settings.sender().clone()
            })
        },
        MailSendTimeout::DEFAULT,
    )
}

/// Sends an already-rendered message through the runtime's mail sender, outside the outbox;
/// maps delivery errors by variant (`map_mail_delivery_error`).
pub async fn send_rendered(
    state: &impl MailRuntimeState,
    to: MailRecipient,
    rendered: RenderedMail,
) -> Result<()> {
    let settings = state.runtime_config().mail_settings();
    let started = std::time::Instant::now();
    let result =
        aster_forge_mail::send_rendered_with(state.mail_sender(), settings.sender(), to, rendered)
            .await;
    state.metrics().record_external_operation(
        "smtp",
        "send",
        if result.is_ok() { "success" } else { "failure" },
        started.elapsed().as_secs_f64(),
    );
    match result {
        Ok(()) => {
            tracing::debug!("rendered mail sent");
            Ok(())
        }
        Err(error) => {
            let error = map_mail_delivery_error(error);
            tracing::debug!(error = %error, "rendered mail send failed");
            Err(error)
        }
    }
}

/// Sends the SMTP connectivity test email reporting the trigger, UTC
/// timestamp, and configured public site URL; bypasses the outbox.
pub async fn send_test_email(
    state: &impl MailRuntimeState,
    email: &str,
    triggered_by: Option<&str>,
) -> Result<()> {
    // No lock: the time leaves the database.
    let timestamp = state.clock().now_unlocked(WaitBound::NoLock)?.to_rfc3339();
    let site_url = site_url::public_site_url(state.runtime_config())
        .unwrap_or_else(|| "(not configured)".to_string());
    let has_triggered_by = triggered_by.is_some();
    let triggered_by = triggered_by.unwrap_or("admin");
    tracing::debug!(has_triggered_by, "mail: sending test email");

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
    .await?;
    tracing::debug!(has_triggered_by, "mail: test email sent");
    Ok(())
}

/// Generates a fresh `cv_`-prefixed verification token; only its SHA-256
/// hash is ever stored server-side.
pub fn build_verification_token() -> String {
    format!("cv_{}", aster_forge_utils::id::new_short_token())
}

/// Maps a delivery error by variant. Its `Display` never holds an address, a subject or the
/// server's reply text, so it is safe in the error message.
pub(super) fn map_mail_delivery_error(error: MailDeliveryError) -> AsterError {
    match &error {
        MailDeliveryError::NotConfigured(_) => AsterError::mail_not_configured(error.to_string()),
        MailDeliveryError::InvalidAddress { .. } => AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::MailAddressInvalid,
            error.to_string(),
        ),
        MailDeliveryError::Message(_) => AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::MailMessageInvalid,
            error.to_string(),
        ),
        MailDeliveryError::Tls(_) => AsterError::config_error(error.to_string()),
        MailDeliveryError::Smtp(_) | MailDeliveryError::TimedOut { .. } => {
            AsterError::mail_delivery_failed(error.to_string())
        }
        MailDeliveryError::ClaimEnded | MailDeliveryError::NotSent => {
            AsterError::internal_error(error.to_string())
        }
    }
}
