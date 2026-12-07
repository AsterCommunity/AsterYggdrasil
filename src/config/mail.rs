//! Mail runtime configuration helpers.

use crate::config::RuntimeConfig;
use crate::errors::{AsterError, Result};
use aster_forge_mail::{
    MailRuntimeSettings,
    normalize_mail_address_config_value as forge_normalize_mail_address_config_value,
    normalize_mail_name_config_value as forge_normalize_mail_name_config_value,
    normalize_mail_security_config_value as forge_normalize_mail_security_config_value,
    normalize_mail_template_body_config_value as forge_normalize_mail_template_body_config_value,
    normalize_mail_template_subject_config_value as forge_normalize_mail_template_subject_config_value,
    normalize_smtp_host_config_value as forge_normalize_smtp_host_config_value,
    normalize_smtp_port_config_value as forge_normalize_smtp_port_config_value, parse_smtp_port,
};
use aster_yggdrasil_model::types::mail::MailTemplate;

pub use crate::config::definitions::{
    MAIL_FROM_ADDRESS_KEY, MAIL_FROM_NAME_KEY, MAIL_SECURITY_KEY, MAIL_SMTP_HOST_KEY,
    MAIL_SMTP_PASSWORD_KEY, MAIL_SMTP_PORT_KEY, MAIL_SMTP_USERNAME_KEY,
    MAIL_TEMPLATE_CONTACT_CHANGE_ADDRESS_IN_USE_HTML_KEY,
    MAIL_TEMPLATE_CONTACT_CHANGE_ADDRESS_IN_USE_SUBJECT_KEY,
    MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_HTML_KEY,
    MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_SUBJECT_KEY,
    MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_HTML_KEY, MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_SUBJECT_KEY,
    MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_HTML_KEY,
    MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_SUBJECT_KEY,
    MAIL_TEMPLATE_LOGIN_EMAIL_CODE_HTML_KEY, MAIL_TEMPLATE_LOGIN_EMAIL_CODE_SUBJECT_KEY,
    MAIL_TEMPLATE_PASSWORD_RESET_HTML_KEY, MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_HTML_KEY,
    MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_SUBJECT_KEY, MAIL_TEMPLATE_PASSWORD_RESET_SUBJECT_KEY,
    MAIL_TEMPLATE_REGISTER_ACTIVATION_HTML_KEY, MAIL_TEMPLATE_REGISTER_ACTIVATION_SUBJECT_KEY,
    MAIL_TEMPLATE_USER_INVITATION_HTML_KEY, MAIL_TEMPLATE_USER_INVITATION_SUBJECT_KEY,
};

/// Assembles the effective SMTP settings (host, port, credentials, sender,
/// and STARTTLS switch) from the runtime config store, applying Forge defaults
/// for missing or invalid values so mail always has a usable configuration.
pub fn runtime_mail_settings(runtime_config: &RuntimeConfig) -> MailRuntimeSettings {
    let smtp_port = runtime_config
        .get(MAIL_SMTP_PORT_KEY)
        .and_then(|raw| parse_smtp_port(&raw))
        .unwrap_or(aster_forge_mail::DEFAULT_MAIL_SMTP_PORT);
    let encryption_enabled =
        runtime_config.get_bool_or(MAIL_SECURITY_KEY, aster_forge_mail::DEFAULT_MAIL_SECURITY);

    MailRuntimeSettings {
        smtp_host: runtime_config.get(MAIL_SMTP_HOST_KEY).unwrap_or_default(),
        smtp_port,
        smtp_username: runtime_config
            .get(MAIL_SMTP_USERNAME_KEY)
            .unwrap_or_default(),
        smtp_password: runtime_config
            .get(MAIL_SMTP_PASSWORD_KEY)
            .unwrap_or_default(),
        from_address: runtime_config
            .get(MAIL_FROM_ADDRESS_KEY)
            .unwrap_or_default(),
        from_name: runtime_config.get(MAIL_FROM_NAME_KEY).unwrap_or_default(),
        encryption_enabled,
    }
}

/// Returns the runtime config key holding the subject line for `code`.
pub fn template_subject_key(code: MailTemplate) -> &'static str {
    match code {
        MailTemplate::RegisterActivation => MAIL_TEMPLATE_REGISTER_ACTIVATION_SUBJECT_KEY,
        MailTemplate::ContactChangeConfirmation => {
            MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_SUBJECT_KEY
        }
        MailTemplate::PasswordReset => MAIL_TEMPLATE_PASSWORD_RESET_SUBJECT_KEY,
        MailTemplate::PasswordResetNotice => MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_SUBJECT_KEY,
        MailTemplate::ContactChangeNotice => MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_SUBJECT_KEY,
        MailTemplate::ContactChangeAddressInUse => {
            MAIL_TEMPLATE_CONTACT_CHANGE_ADDRESS_IN_USE_SUBJECT_KEY
        }
        MailTemplate::ExternalAuthEmailVerification => {
            MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_SUBJECT_KEY
        }
        MailTemplate::LoginEmailCode => MAIL_TEMPLATE_LOGIN_EMAIL_CODE_SUBJECT_KEY,
        MailTemplate::UserInvitation => MAIL_TEMPLATE_USER_INVITATION_SUBJECT_KEY,
    }
}

/// Returns the runtime config key holding the HTML body for `code`.
pub fn template_html_key(code: MailTemplate) -> &'static str {
    match code {
        MailTemplate::RegisterActivation => MAIL_TEMPLATE_REGISTER_ACTIVATION_HTML_KEY,
        MailTemplate::ContactChangeConfirmation => {
            MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_HTML_KEY
        }
        MailTemplate::PasswordReset => MAIL_TEMPLATE_PASSWORD_RESET_HTML_KEY,
        MailTemplate::PasswordResetNotice => MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_HTML_KEY,
        MailTemplate::ContactChangeNotice => MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_HTML_KEY,
        MailTemplate::ContactChangeAddressInUse => {
            MAIL_TEMPLATE_CONTACT_CHANGE_ADDRESS_IN_USE_HTML_KEY
        }
        MailTemplate::ExternalAuthEmailVerification => {
            MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_HTML_KEY
        }
        MailTemplate::LoginEmailCode => MAIL_TEMPLATE_LOGIN_EMAIL_CODE_HTML_KEY,
        MailTemplate::UserInvitation => MAIL_TEMPLATE_USER_INVITATION_HTML_KEY,
    }
}

/// Returns the bundled default subject line for `code`, compiled in from the
/// `mail_templates/` directory.
pub fn default_template_subject(code: MailTemplate) -> &'static str {
    match code {
        MailTemplate::RegisterActivation => {
            include_str!("mail_templates/register_activation.subject.txt")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ContactChangeConfirmation => {
            include_str!("mail_templates/contact_change_confirmation.subject.txt")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::PasswordReset => {
            include_str!("mail_templates/password_reset.subject.txt").trim_end_matches(['\r', '\n'])
        }
        MailTemplate::PasswordResetNotice => {
            include_str!("mail_templates/password_reset_notice.subject.txt")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ContactChangeNotice => {
            include_str!("mail_templates/contact_change_notice.subject.txt")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ContactChangeAddressInUse => {
            include_str!("mail_templates/contact_change_address_in_use.subject.txt")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ExternalAuthEmailVerification => {
            include_str!("mail_templates/external_auth_email_verification.subject.txt")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::LoginEmailCode => include_str!("mail_templates/login_email_code.subject.txt")
            .trim_end_matches(['\r', '\n']),
        MailTemplate::UserInvitation => include_str!("mail_templates/user_invitation.subject.txt")
            .trim_end_matches(['\r', '\n']),
    }
}

/// Returns the bundled default HTML body for `code`, compiled in from the
/// `mail_templates/` directory.
pub fn default_template_html(code: MailTemplate) -> &'static str {
    match code {
        MailTemplate::RegisterActivation => {
            include_str!("mail_templates/register_activation.html").trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ContactChangeConfirmation => {
            include_str!("mail_templates/contact_change_confirmation.html")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::PasswordReset => {
            include_str!("mail_templates/password_reset.html").trim_end_matches(['\r', '\n'])
        }
        MailTemplate::PasswordResetNotice => {
            include_str!("mail_templates/password_reset_notice.html").trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ContactChangeNotice => {
            include_str!("mail_templates/contact_change_notice.html").trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ContactChangeAddressInUse => {
            include_str!("mail_templates/contact_change_address_in_use.html")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::ExternalAuthEmailVerification => {
            include_str!("mail_templates/external_auth_email_verification.html")
                .trim_end_matches(['\r', '\n'])
        }
        MailTemplate::LoginEmailCode => {
            include_str!("mail_templates/login_email_code.html").trim_end_matches(['\r', '\n'])
        }
        MailTemplate::UserInvitation => {
            include_str!("mail_templates/user_invitation.html").trim_end_matches(['\r', '\n'])
        }
    }
}

/// Returns the configured subject for `code`, falling back to the bundled
/// default when the runtime value is missing or blank.
pub fn template_subject(runtime_config: &RuntimeConfig, code: MailTemplate) -> String {
    runtime_config
        .get(template_subject_key(code))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default_template_subject(code).to_string())
}

/// Returns the configured HTML body for `code`, falling back to the bundled
/// default when the runtime value is missing or blank.
pub fn template_html(runtime_config: &RuntimeConfig, code: MailTemplate) -> String {
    runtime_config
        .get(template_html_key(code))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default_template_html(code).to_string())
}

/// Validates a stored SMTP host value (hostname or IP, no scheme or port).
pub fn normalize_smtp_host_config_value(value: &str) -> Result<String> {
    forge_normalize_smtp_host_config_value(value).map_err(map_mail_config_error)
}

/// Validates a stored SMTP port value as a number in the valid port range.
pub fn normalize_smtp_port_config_value(value: &str) -> Result<String> {
    forge_normalize_smtp_port_config_value(value).map_err(map_mail_config_error)
}

/// Validates a stored sender address value as a syntactically valid email.
pub fn normalize_mail_address_config_value(value: &str) -> Result<String> {
    forge_normalize_mail_address_config_value(value).map_err(map_mail_config_error)
}

/// Validates a stored sender display-name value (no control characters or
/// line breaks).
pub fn normalize_mail_name_config_value(value: &str) -> Result<String> {
    forge_normalize_mail_name_config_value(value).map_err(map_mail_config_error)
}

/// Validates a stored `mail_security` value as a boolean switch that controls
/// whether SMTP transport encryption is enabled.
pub fn normalize_mail_security_config_value(value: &str) -> Result<String> {
    forge_normalize_mail_security_config_value(value).map_err(map_mail_config_error)
}

/// Validates a stored template subject value: single line, no newlines, so it
/// cannot inject extra SMTP headers.
pub fn normalize_mail_template_subject_config_value(value: &str) -> Result<String> {
    forge_normalize_mail_template_subject_config_value(value).map_err(map_mail_config_error)
}

/// Validates a stored template HTML body value and normalizes CRLF line
/// endings to plain LF.
pub fn normalize_mail_template_body_config_value(value: &str) -> Result<String> {
    forge_normalize_mail_template_body_config_value(value).map_err(map_mail_config_error)
}

fn map_mail_config_error(error: aster_forge_mail::MailConfigError) -> AsterError {
    AsterError::validation_error(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        MAIL_SECURITY_KEY, MAIL_SMTP_PORT_KEY, default_template_subject,
        normalize_mail_security_config_value, normalize_mail_template_body_config_value,
        normalize_mail_template_subject_config_value, runtime_mail_settings, template_html,
        template_subject,
    };
    use crate::config::RuntimeConfig;
    use crate::config::definitions::CONFIG_CATEGORY_MAIL_CONFIG;
    use aster_forge_config::SystemConfigEntry;
    use aster_forge_utils::time::{Clock, SystemClock};
    use aster_yggdrasil_model::types::mail::MailTemplate;

    fn config_model(key: &str, value: &str) -> SystemConfigEntry {
        SystemConfigEntry {
            id: 1,
            key: key.to_string(),
            value: value.to_string(),
            value_type: aster_forge_config::ConfigValueType::String,
            requires_restart: false,
            is_sensitive: false,
            source: aster_forge_config::ConfigSource::System,
            visibility: aster_forge_config::ConfigVisibility::Private,
            namespace: String::new(),
            category: CONFIG_CATEGORY_MAIL_CONFIG.to_string(),
            description: "test".to_string(),
            updated_at: SystemClock.now(),
            updated_by: None,
        }
    }

    #[test]
    fn runtime_mail_settings_use_secure_defaults_when_config_missing() {
        let runtime_config = RuntimeConfig::new();
        let settings = runtime_mail_settings(&runtime_config);

        assert_eq!(settings.smtp_port, aster_forge_mail::DEFAULT_MAIL_SMTP_PORT);
        assert_eq!(
            settings.encryption_enabled,
            aster_forge_mail::DEFAULT_MAIL_SECURITY
        );
    }

    #[test]
    fn runtime_mail_settings_read_boolean_security_values() {
        let runtime_config = RuntimeConfig::new();
        runtime_config.apply(config_model(MAIL_SMTP_PORT_KEY, "465"));
        runtime_config.apply(config_model(MAIL_SECURITY_KEY, "false"));

        let settings = runtime_mail_settings(&runtime_config);

        assert_eq!(settings.smtp_port, 465);
        assert!(!settings.encryption_enabled);
    }

    #[test]
    fn normalize_mail_security_config_value_normalizes_boolean_values() {
        assert_eq!(
            normalize_mail_security_config_value(" true ").unwrap(),
            "true"
        );
        assert_eq!(
            normalize_mail_security_config_value("OFF").unwrap(),
            "false"
        );
    }

    #[test]
    fn template_defaults_are_used_when_runtime_config_missing() {
        let runtime_config = RuntimeConfig::new();

        assert_eq!(
            template_subject(&runtime_config, MailTemplate::RegisterActivation),
            default_template_subject(MailTemplate::RegisterActivation)
        );
        assert!(
            template_html(&runtime_config, MailTemplate::RegisterActivation)
                .starts_with("<!doctype html>")
        );
        assert!(
            template_html(&runtime_config, MailTemplate::RegisterActivation)
                .contains("{{verification_url}}")
        );
    }

    #[test]
    fn normalize_mail_template_subject_rejects_newlines() {
        assert!(normalize_mail_template_subject_config_value("hello\nworld").is_err());
    }

    #[test]
    fn normalize_mail_template_body_normalizes_crlf() {
        assert_eq!(
            normalize_mail_template_body_config_value("line1\r\nline2").unwrap(),
            "line1\nline2"
        );
    }
}
