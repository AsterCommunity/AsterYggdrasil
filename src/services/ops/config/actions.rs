use std::collections::BTreeMap;

use crate::config::auth_runtime::captcha_policy_with_pending;
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::yggdrasil::{YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CaptchaRuntimeState, ConfigSyncRuntimeState, MailRuntimeState, MetricsRuntimeState,
    SharedRuntimeState,
};
use crate::services::mail::{audit as mail_audit, sender as mail_sender};
use crate::services::{
    auth::captcha,
    ops::audit::{self, AuditContext},
    yggdrasil::signature,
};
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use aster_forge_config::system::{ConfigValue, SystemConfigUpsert};
use aster_forge_validation::email::NormalizedEmail;

/// Config key whose actions operate on the mail subsystem.
pub const MAIL_CONFIG_ACTION_KEY: &str = "mail";
/// Config key whose actions operate on the auth captcha subsystem.
pub const AUTH_CAPTCHA_CONFIG_ACTION_KEY: &str = "auth_captcha";
/// Config key whose actions operate on the Yggdrasil signature subsystem.
pub const YGGDRASIL_CONFIG_ACTION_KEY: &str = "yggdrasil";

pub(crate) trait ConfigActionRuntimeState:
    SharedRuntimeState
    + CaptchaRuntimeState
    + MailRuntimeState
    + ConfigSyncRuntimeState
    + MetricsRuntimeState
{
}

impl<T> ConfigActionRuntimeState for T where
    T: SharedRuntimeState
        + CaptchaRuntimeState
        + MailRuntimeState
        + ConfigSyncRuntimeState
        + MetricsRuntimeState
{
}

/// Side-effecting admin operations executable against a config group,
/// beyond plain value edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub enum ConfigActionType {
    /// Sends a test email through the currently configured SMTP settings.
    SendTestEmail,
    /// Renders a captcha preview with the current captcha settings.
    PreviewCaptcha,
    /// Rotates the Yggdrasil signature key pair and republishes the public key.
    RotateYggdrasilSignatureKey,
}

impl ConfigActionType {
    /// Canonical snake_case name used on the wire and in audit records.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SendTestEmail => "send_test_email",
            Self::PreviewCaptcha => "preview_captcha",
            Self::RotateYggdrasilSignatureKey => "rotate_yggdrasil_signature_key",
        }
    }

    const fn should_audit(self) -> bool {
        match self {
            Self::SendTestEmail | Self::RotateYggdrasilSignatureKey => true,
            Self::PreviewCaptcha => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Result payload returned to the admin after a config action executes.
pub struct ConfigActionResult {
    /// Human-readable outcome line for the admin UI.
    pub message: String,
    /// Recipient of a test email, when the action sent one.
    pub target_email: Option<String>,
    /// Rendered preview value (e.g. captcha SVG/URL), when the action
    /// produces one.
    pub value: Option<String>,
}

/// Admin request to execute one config action against a config group.
#[derive(Debug, Clone, Copy)]
pub struct ExecuteConfigActionInput<'a> {
    /// Config group to run the action against (mail, auth_captcha, yggdrasil).
    pub key: &'a str,
    /// Which operation to execute.
    pub action: ConfigActionType,
    /// Admin user the action is attributed to for audit.
    pub actor_user_id: i64,
    /// Draft values the action should use instead of the stored config, when
    /// the admin wants to test unsaved settings.
    pub values: Option<&'a BTreeMap<String, ConfigValue>>,
}

pub(crate) async fn execute_action_with_audit(
    state: &impl ConfigActionRuntimeState,
    input: ExecuteConfigActionInput<'_>,
    audit_ctx: &AuditContext,
) -> Result<ConfigActionResult> {
    tracing::debug!(
        key = input.key,
        action = %input.action.as_str(),
        actor_user_id = input.actor_user_id,
        has_values = input.values.is_some_and(|values| !values.is_empty()),
        "executing config action"
    );
    let action_result = match input.key {
        MAIL_CONFIG_ACTION_KEY => execute_mail_action(state, input, audit_ctx).await,
        AUTH_CAPTCHA_CONFIG_ACTION_KEY => execute_auth_captcha_action(state, input).await,
        YGGDRASIL_CONFIG_ACTION_KEY => execute_yggdrasil_action(state, input).await,
        key => Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::ConfigActionNotFound,
            format!("config action target '{key}'"),
        )),
    }?;
    tracing::debug!(
        key = input.key,
        action = %input.action.as_str(),
        target_email = action_result.target_email.as_deref().unwrap_or(""),
        "config action executed"
    );
    if input.action.should_audit() {
        audit::log_with_details(
            state,
            audit_ctx,
            audit::AuditAction::ConfigActionExecute,
            audit::AuditEntityType::SystemConfig,
            None,
            Some(input.key),
            || {
                audit::details(audit::ConfigActionDetails {
                    action: input.action.as_str(),
                    target_email: action_result.target_email.as_deref(),
                })
            },
        )
        .await;
    }
    Ok(action_result)
}

async fn execute_mail_action(
    state: &impl ConfigActionRuntimeState,
    input: ExecuteConfigActionInput<'_>,
    audit_ctx: &AuditContext,
) -> Result<ConfigActionResult> {
    match input.action {
        ConfigActionType::SendTestEmail => {
            let actor = crate::services::user::account::AccountUser::find(
                state.reader_db(),
                state.accounts().accounts(),
                aster_forge_auth::AccountId::new(input.actor_user_id),
            )
            .await?
            .ok_or_else(|| {
                AsterError::record_not_found_code(
                    crate::api::error_code::AsterErrorCode::UserNotFound,
                    "user not found",
                )
            })?;
            let requested_target = mail_action_target_email(input.values)?;
            let requested_target = requested_target.as_deref().unwrap_or(actor.email());
            if requested_target.trim().is_empty() {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::MailAddressInvalid,
                    "target_email is required",
                ));
            }
            let normalized_target = NormalizedEmail::parse(requested_target)
                .map_err(|error| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::AuthEmailInvalid,
                        error.to_string(),
                    )
                })?
                .into_string();

            tracing::debug!(
                actor_user_id = input.actor_user_id,
                actor_username = %actor.username(),
                target_email = %normalized_target,
                action = %input.action.as_str(),
                "config: executing mail action"
            );

            let result =
                mail_sender::send_test_email(state, &normalized_target, Some(actor.username()))
                    .await;
            let ip_address = audit_ctx.ip_address.as_deref();
            let user_agent = audit_ctx.user_agent.as_deref();
            match &result {
                Ok(()) => {
                    mail_audit::log_send(
                        state,
                        mail_audit::MailAuditInput {
                            actor_user_id: input.actor_user_id,
                            ip_address,
                            user_agent,
                            to_address: &normalized_target,
                            to_name: None,
                            template_code: "smtp_test",
                            subject: Some("AsterYggdrasil SMTP test"),
                            outbox_id: None,
                            attempt_count: None,
                            error: None,
                            correlation_id: None,
                        },
                    )
                    .await;
                }
                Err(error) => {
                    let error_message = error.to_string();
                    mail_audit::log_delivery_failed(
                        state,
                        mail_audit::MailAuditInput {
                            actor_user_id: input.actor_user_id,
                            ip_address,
                            user_agent,
                            to_address: &normalized_target,
                            to_name: None,
                            template_code: "smtp_test",
                            subject: Some("AsterYggdrasil SMTP test"),
                            outbox_id: None,
                            attempt_count: None,
                            error: Some(&error_message),
                            correlation_id: None,
                        },
                    )
                    .await;
                }
            }
            result?;

            tracing::debug!(
                actor_user_id = input.actor_user_id,
                target_email = %normalized_target,
                "config mail test email completed"
            );
            Ok(ConfigActionResult {
                message: format!("Test email sent to {normalized_target}"),
                target_email: Some(normalized_target),
                value: None,
            })
        }
        ConfigActionType::RotateYggdrasilSignatureKey => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
            "rotate_yggdrasil_signature_key is only supported by yggdrasil config actions",
        )),
        ConfigActionType::PreviewCaptcha => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
            "preview_captcha is only supported by auth captcha config actions",
        )),
    }
}

fn mail_action_target_email(
    values: Option<&BTreeMap<String, ConfigValue>>,
) -> Result<Option<String>> {
    let Some(values) = values else {
        return Ok(None);
    };
    let mut target_email = None;
    for (key, value) in values {
        if key != "target_email" {
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
                format!("{key} is not supported by mail config actions"),
            ));
        }
        let ConfigValue::String(value) = value else {
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
                "target_email action value must be a string",
            ));
        };
        let value = value.trim();
        if !value.is_empty() {
            target_email = Some(value.to_string());
        }
    }
    Ok(target_email)
}

async fn execute_auth_captcha_action(
    state: &impl ConfigActionRuntimeState,
    input: ExecuteConfigActionInput<'_>,
) -> Result<ConfigActionResult> {
    match input.action {
        ConfigActionType::PreviewCaptcha => {
            let overrides = normalize_captcha_action_values(state, input.values)?;
            let policy =
                captcha_policy_with_pending(state.runtime_config().values().as_ref(), &overrides)
                    .map_err(|error| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::ConfigValidationFailed,
                        error.to_string(),
                    )
                })?;
            Ok(ConfigActionResult {
                message: "Captcha preview generated".to_string(),
                target_email: None,
                value: Some(captcha::preview_image(state, &policy).await?),
            })
        }
        ConfigActionType::SendTestEmail => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
            "send_test_email is only supported by mail config actions",
        )),
        ConfigActionType::RotateYggdrasilSignatureKey => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
            "rotate_yggdrasil_signature_key is only supported by yggdrasil config actions",
        )),
    }
}

async fn execute_yggdrasil_action(
    state: &impl ConfigActionRuntimeState,
    input: ExecuteConfigActionInput<'_>,
) -> Result<ConfigActionResult> {
    match input.action {
        ConfigActionType::RotateYggdrasilSignatureKey => {
            tracing::debug!(
                actor_user_id = input.actor_user_id,
                "rotating yggdrasil signature key"
            );
            let private_key = signature::generate_private_key_pem(4096)?;
            let public_key = signature::public_key_pem_from_private_key_pem(&private_key)?;
            // Stored sealed; the plaintext key leaves this function only inside the envelope.
            let sealed = signature::seal_private_key(&state.config().secrets.keys(), &private_key)?;
            let values = state.runtime_config().values();
            for (key, value) in [
                (YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(), &sealed),
                (YGGDRASIL_SIGNATURE_PUBLIC_KEY.key(), &public_key),
            ] {
                let saved = state
                    .system_config()
                    .upsert(SystemConfigUpsert {
                        value: CONFIG_REGISTRY.storage_value(values.as_ref(), key, value)?,
                        visibility: None,
                        sensitivity: None,
                        updated_by: Some(input.actor_user_id),
                    })
                    .await?;
                values.apply(saved);
            }
            super::system::publish_config_reload(
                state,
                [
                    YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
                    YGGDRASIL_SIGNATURE_PUBLIC_KEY.key(),
                ],
                "upsert",
            )
            .await?;
            tracing::debug!(
                actor_user_id = input.actor_user_id,
                "yggdrasil signature key rotated"
            );

            Ok(ConfigActionResult {
                message: "Yggdrasil signature key rotated; new profile and hasJoined texture properties will be signed with the new key".to_string(),
                target_email: None,
                value: None,
            })
        }
        ConfigActionType::SendTestEmail => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
            "send_test_email is only supported by mail config actions",
        )),
        ConfigActionType::PreviewCaptcha => Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
            "preview_captcha is only supported by auth captcha config actions",
        )),
    }
}

fn normalize_captcha_action_values(
    state: &impl ConfigActionRuntimeState,
    values: Option<&BTreeMap<String, ConfigValue>>,
) -> Result<BTreeMap<String, String>> {
    let mut overrides = BTreeMap::new();
    let Some(values) = values else {
        return Ok(overrides);
    };

    for (key, value) in values {
        if !is_auth_captcha_config_key(key) {
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::ConfigActionInvalid,
                format!("{key} is not supported by captcha preview"),
            ));
        }
        let storage_value = CONFIG_REGISTRY.value_to_storage_for_key(
            state.runtime_config().values().as_ref(),
            key,
            value,
        )?;
        overrides.insert(key.clone(), storage_value.as_str().to_owned());
    }

    Ok(overrides)
}

fn is_auth_captcha_config_key(key: &str) -> bool {
    use crate::config::auth_runtime::{
        AUTH_CAPTCHA_ENABLED, AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED, AUTH_CAPTCHA_LENGTH,
        AUTH_CAPTCHA_LOGIN_REQUIRED, AUTH_CAPTCHA_MAX_ATTEMPTS, AUTH_CAPTCHA_PRESET,
        AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED, AUTH_CAPTCHA_REGISTER_REQUIRED,
        AUTH_CAPTCHA_TTL_SECS,
    };
    [
        AUTH_CAPTCHA_ENABLED.key(),
        AUTH_CAPTCHA_LOGIN_REQUIRED.key(),
        AUTH_CAPTCHA_REGISTER_REQUIRED.key(),
        AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED.key(),
        AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED.key(),
        AUTH_CAPTCHA_TTL_SECS.key(),
        AUTH_CAPTCHA_PRESET.key(),
        AUTH_CAPTCHA_LENGTH.key(),
        AUTH_CAPTCHA_MAX_ATTEMPTS.key(),
    ]
    .contains(&key)
}

#[cfg(test)]
mod tests {
    use super::{
        AUTH_CAPTCHA_CONFIG_ACTION_KEY, ConfigActionType, ConfigValue, MAIL_CONFIG_ACTION_KEY,
        YGGDRASIL_CONFIG_ACTION_KEY, mail_action_target_email,
    };
    use std::collections::BTreeMap;

    #[test]
    fn config_action_type_exposes_stable_wire_value() {
        assert_eq!(ConfigActionType::SendTestEmail.as_str(), "send_test_email");
        assert_eq!(ConfigActionType::PreviewCaptcha.as_str(), "preview_captcha");
        assert_eq!(
            ConfigActionType::RotateYggdrasilSignatureKey.as_str(),
            "rotate_yggdrasil_signature_key"
        );
        assert_eq!(MAIL_CONFIG_ACTION_KEY, "mail");
        assert_eq!(AUTH_CAPTCHA_CONFIG_ACTION_KEY, "auth_captcha");
        assert_eq!(YGGDRASIL_CONFIG_ACTION_KEY, "yggdrasil");
    }

    #[test]
    fn mail_action_target_email_reads_values() {
        let mut values = BTreeMap::new();
        values.insert(
            "target_email".to_string(),
            ConfigValue::String(" ops@example.com ".to_string()),
        );

        assert_eq!(
            mail_action_target_email(Some(&values)).unwrap().as_deref(),
            Some("ops@example.com")
        );

        values.insert(
            "target_email".to_string(),
            ConfigValue::String("   ".to_string()),
        );
        assert_eq!(mail_action_target_email(Some(&values)).unwrap(), None);
    }

    #[test]
    fn mail_action_target_email_rejects_invalid_values() {
        let mut unknown = BTreeMap::new();
        unknown.insert(
            "unexpected".to_string(),
            ConfigValue::String("value".to_string()),
        );
        assert!(mail_action_target_email(Some(&unknown)).is_err());

        let mut invalid = BTreeMap::new();
        invalid.insert(
            "target_email".to_string(),
            ConfigValue::StringArray(vec!["ops@example.com".to_string()]),
        );
        assert!(mail_action_target_email(Some(&invalid)).is_err());
    }
}
