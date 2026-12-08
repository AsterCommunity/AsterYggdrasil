use super::{
    AUTH_ACCESS_TOKEN_TTL_SECS_KEY, AUTH_ALLOW_USER_REGISTRATION_KEY, AUTH_CAPTCHA_ENABLED_KEY,
    AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED_KEY, AUTH_CAPTCHA_LENGTH_KEY,
    AUTH_CAPTCHA_LOGIN_REQUIRED_KEY, AUTH_CAPTCHA_MAX_ATTEMPTS_KEY, AUTH_CAPTCHA_PRESET_KEY,
    AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED_KEY, AUTH_CAPTCHA_REGISTER_REQUIRED_KEY,
    AUTH_CAPTCHA_TTL_SECS_KEY, AUTH_CONTACT_CHANGE_TTL_SECS_KEY,
    AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS_KEY, AUTH_COOKIE_SECURE_KEY,
    AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK_KEY, AUTH_EMAIL_CODE_LOGIN_ENABLED_KEY,
    AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS_KEY, AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY,
    AUTH_PASSKEY_LOGIN_ENABLED_KEY, AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY,
    AUTH_PASSWORD_RESET_TTL_SECS_KEY, AUTH_REFRESH_TOKEN_TTL_SECS_KEY,
    AUTH_REGISTER_ACTIVATION_ENABLED_KEY, AUTH_REGISTER_ACTIVATION_TTL_SECS_KEY,
    CaptchaRenderPreset, DEFAULT_AUTH_ACCESS_TOKEN_TTL, DEFAULT_AUTH_ALLOW_USER_REGISTRATION,
    DEFAULT_AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED, DEFAULT_AUTH_CAPTCHA_LENGTH,
    DEFAULT_AUTH_CAPTCHA_LOGIN_REQUIRED, DEFAULT_AUTH_CAPTCHA_MAX_ATTEMPTS,
    DEFAULT_AUTH_CAPTCHA_PRESET, DEFAULT_AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED,
    DEFAULT_AUTH_CAPTCHA_REGISTER_REQUIRED, DEFAULT_AUTH_CAPTCHA_TTL_SECS,
    DEFAULT_AUTH_CONTACT_CHANGE_TTL_SECS, DEFAULT_AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS,
    DEFAULT_AUTH_COOKIE_SECURE, DEFAULT_AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK,
    DEFAULT_AUTH_EMAIL_CODE_LOGIN_ENABLED, DEFAULT_AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS,
    DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS, DEFAULT_AUTH_PASSKEY_LOGIN_ENABLED,
    DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS, DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS,
    DEFAULT_AUTH_REFRESH_TOKEN_TTL, DEFAULT_AUTH_REGISTER_ACTIVATION_ENABLED,
    DEFAULT_AUTH_REGISTER_ACTIVATION_TTL_SECS, MAX_AUTH_CAPTCHA_LENGTH,
    MAX_AUTH_CAPTCHA_MAX_ATTEMPTS, MIN_AUTH_CAPTCHA_LENGTH, MIN_AUTH_CAPTCHA_MAX_ATTEMPTS,
    RuntimeAuthPolicy, RuntimeCaptchaPolicy, RuntimeContactVerificationPolicy,
    RuntimeEmailCodeLoginPolicy, ensure_stored_token_lifetimes, normalize_auth_bool_config_value,
    normalize_captcha_length_config_value, normalize_captcha_max_attempts_config_value,
    normalize_captcha_preset_config_value, normalize_email_code_login_bool_config_value,
    normalize_positive_seconds_config_value, normalize_token_lifetime_config_value,
};
use crate::config::RuntimeConfig;
use crate::config::definitions::CONFIG_CATEGORY_AUTH_SESSION;
use crate::runtime::test_support::wall_now;
use aster_forge_config::SystemConfigEntry;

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
        category: CONFIG_CATEGORY_AUTH_SESSION.to_string(),
        description: "test".to_string(),
        updated_at: wall_now(),
        updated_by: None,
    }
}

#[test]
fn runtime_auth_policy_uses_defaults_when_config_missing() {
    let runtime_config = RuntimeConfig::new();
    let policy = RuntimeAuthPolicy::from_runtime_config(&runtime_config);

    assert_eq!(policy.cookie_secure, DEFAULT_AUTH_COOKIE_SECURE);
    assert_eq!(
        policy.allow_user_registration,
        DEFAULT_AUTH_ALLOW_USER_REGISTRATION
    );
    assert_eq!(
        policy.register_activation_enabled,
        DEFAULT_AUTH_REGISTER_ACTIVATION_ENABLED
    );
    assert_eq!(
        policy.passkey_login_enabled,
        DEFAULT_AUTH_PASSKEY_LOGIN_ENABLED
    );
    assert_eq!(policy.access_token_ttl, DEFAULT_AUTH_ACCESS_TOKEN_TTL);
    assert_eq!(policy.refresh_token_ttl, DEFAULT_AUTH_REFRESH_TOKEN_TTL);
}

#[test]
fn runtime_auth_policy_reads_runtime_values() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_COOKIE_SECURE_KEY, "false"));
    runtime_config.apply(config_model(AUTH_ALLOW_USER_REGISTRATION_KEY, "false"));
    runtime_config.apply(config_model(AUTH_REGISTER_ACTIVATION_ENABLED_KEY, "false"));
    runtime_config.apply(config_model(AUTH_PASSKEY_LOGIN_ENABLED_KEY, "false"));
    runtime_config.apply(config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "120"));
    runtime_config.apply(config_model(AUTH_REFRESH_TOKEN_TTL_SECS_KEY, "3600"));

    let policy = RuntimeAuthPolicy::from_runtime_config(&runtime_config);

    assert!(!policy.cookie_secure);
    assert!(!policy.allow_user_registration);
    assert!(!policy.register_activation_enabled);
    assert!(!policy.passkey_login_enabled);
    assert_eq!(policy.access_token_ttl.as_secs(), 120);
    assert_eq!(policy.refresh_token_ttl.as_secs(), 3600);
}

#[test]
fn runtime_auth_policy_rejects_invalid_bool_values_to_defaults() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_COOKIE_SECURE_KEY, "maybe"));
    runtime_config.apply(config_model(AUTH_ALLOW_USER_REGISTRATION_KEY, "unknown"));
    runtime_config.apply(config_model(
        AUTH_REGISTER_ACTIVATION_ENABLED_KEY,
        "sometimes",
    ));
    runtime_config.apply(config_model(AUTH_PASSKEY_LOGIN_ENABLED_KEY, "maybe"));

    let policy = RuntimeAuthPolicy::from_runtime_config(&runtime_config);

    assert_eq!(policy.cookie_secure, DEFAULT_AUTH_COOKIE_SECURE);
    assert_eq!(
        policy.allow_user_registration,
        DEFAULT_AUTH_ALLOW_USER_REGISTRATION
    );
    assert_eq!(
        policy.register_activation_enabled,
        DEFAULT_AUTH_REGISTER_ACTIVATION_ENABLED
    );
    assert_eq!(
        policy.passkey_login_enabled,
        DEFAULT_AUTH_PASSKEY_LOGIN_ENABLED
    );
}

/// A token lifetime that arrives invalid while the instance runs keeps
/// the last valid one; removing the key returns to the default.
#[test]
fn invalid_token_lifetime_keeps_the_last_valid_one() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "120"));
    for invalid in ["0", "-1", "abc", "31536001"] {
        runtime_config.apply(config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, invalid));
        let policy = RuntimeAuthPolicy::from_runtime_config(&runtime_config);
        assert_eq!(policy.access_token_ttl.as_secs(), 120, "{invalid}");
    }

    runtime_config.remove(AUTH_ACCESS_TOKEN_TTL_SECS_KEY);
    let policy = RuntimeAuthPolicy::from_runtime_config(&runtime_config);
    assert_eq!(policy.access_token_ttl, DEFAULT_AUTH_ACCESS_TOKEN_TTL);
}

#[test]
fn token_lifetime_normalizer_refuses_values_outside_forge_range() {
    assert_eq!(
        normalize_token_lifetime_config_value(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, " 31536000 ")
            .unwrap(),
        "31536000"
    );
    for refused in ["0", "-1", "abc", "31536001", "18446744073709551616"] {
        let error = normalize_token_lifetime_config_value(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, refused)
            .unwrap_err();
        assert!(
            error.message().contains(AUTH_ACCESS_TOKEN_TTL_SECS_KEY)
                && error.message().contains("1 to 31536000"),
            "{refused}: {}",
            error.message()
        );
    }
}

/// A stored token lifetime the instance can't run with refuses startup
/// and names every invalid key, never the stored value.
#[test]
fn stored_token_lifetimes_out_of_range_refuse_startup() {
    assert!(
        ensure_stored_token_lifetimes(&[
            config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "900"),
            config_model(AUTH_REFRESH_TOKEN_TTL_SECS_KEY, "604800"),
        ])
        .is_ok()
    );

    let error = ensure_stored_token_lifetimes(&[
        config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "0"),
        config_model(AUTH_REFRESH_TOKEN_TTL_SECS_KEY, "99999999999"),
    ])
    .unwrap_err();
    let message = error.message();
    assert!(
        message.contains(AUTH_ACCESS_TOKEN_TTL_SECS_KEY),
        "{message}"
    );
    assert!(
        message.contains(AUTH_REFRESH_TOKEN_TTL_SECS_KEY),
        "{message}"
    );
    assert!(!message.contains("99999999999"), "{message}");

    let only_refresh =
        ensure_stored_token_lifetimes(&[config_model(AUTH_REFRESH_TOKEN_TTL_SECS_KEY, "abc")])
            .unwrap_err();
    assert!(
        !only_refresh
            .message()
            .contains(AUTH_ACCESS_TOKEN_TTL_SECS_KEY)
    );
}

#[test]
fn runtime_contact_verification_policy_reads_values_and_defaults_invalid_input() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_REGISTER_ACTIVATION_TTL_SECS_KEY, "120"));
    runtime_config.apply(config_model(AUTH_CONTACT_CHANGE_TTL_SECS_KEY, "240"));
    runtime_config.apply(config_model(AUTH_PASSWORD_RESET_TTL_SECS_KEY, "0"));
    runtime_config.apply(config_model(
        AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS_KEY,
        "30",
    ));
    runtime_config.apply(config_model(
        AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY,
        "bad",
    ));

    let policy = RuntimeContactVerificationPolicy::from_runtime_config(&runtime_config);

    assert_eq!(policy.register_activation_ttl_secs, 120);
    assert_eq!(policy.contact_change_ttl_secs, 240);
    assert_eq!(
        policy.password_reset_ttl_secs,
        DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS
    );
    assert_eq!(policy.resend_cooldown_secs, 30);
    assert_eq!(
        policy.password_reset_request_cooldown_secs,
        DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS
    );
}

#[test]
fn runtime_contact_verification_policy_uses_defaults_when_config_missing() {
    let runtime_config = RuntimeConfig::new();
    let policy = RuntimeContactVerificationPolicy::from_runtime_config(&runtime_config);

    assert_eq!(
        policy.register_activation_ttl_secs,
        DEFAULT_AUTH_REGISTER_ACTIVATION_TTL_SECS
    );
    assert_eq!(
        policy.contact_change_ttl_secs,
        DEFAULT_AUTH_CONTACT_CHANGE_TTL_SECS
    );
    assert_eq!(
        policy.password_reset_ttl_secs,
        DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS
    );
    assert_eq!(
        policy.resend_cooldown_secs,
        DEFAULT_AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
    );
    assert_eq!(
        policy.password_reset_request_cooldown_secs,
        DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS
    );
}

#[test]
fn runtime_email_code_login_policy_uses_safe_defaults() {
    let runtime_config = RuntimeConfig::new();
    let policy = RuntimeEmailCodeLoginPolicy::from_runtime_config(&runtime_config);

    assert_eq!(policy.enabled, DEFAULT_AUTH_EMAIL_CODE_LOGIN_ENABLED);
    assert_eq!(
        policy.allow_totp_fallback,
        DEFAULT_AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK
    );
    assert_eq!(policy.ttl_secs, DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS);
    assert_eq!(
        policy.resend_cooldown_secs,
        DEFAULT_AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS
    );
}

#[test]
fn runtime_email_code_login_policy_reads_valid_values() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_EMAIL_CODE_LOGIN_ENABLED_KEY, "on"));
    runtime_config.apply(config_model(
        AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK_KEY,
        "1",
    ));
    runtime_config.apply(config_model(AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY, "1"));
    runtime_config.apply(config_model(
        AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS_KEY,
        "60",
    ));

    let policy = RuntimeEmailCodeLoginPolicy::from_runtime_config(&runtime_config);

    assert!(policy.enabled);
    assert!(policy.allow_totp_fallback);
    assert_eq!(policy.ttl_secs, 1);
    assert_eq!(policy.resend_cooldown_secs, 60);
}

#[test]
fn runtime_email_code_login_policy_rejects_invalid_values_to_defaults() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_EMAIL_CODE_LOGIN_ENABLED_KEY, "maybe"));
    runtime_config.apply(config_model(
        AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK_KEY,
        "perhaps",
    ));
    runtime_config.apply(config_model(AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY, "0"));
    runtime_config.apply(config_model(
        AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS_KEY,
        "not-a-number",
    ));

    let policy = RuntimeEmailCodeLoginPolicy::from_runtime_config(&runtime_config);

    assert!(!policy.enabled);
    assert!(!policy.allow_totp_fallback);
    assert_eq!(policy.ttl_secs, DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS);
    assert_eq!(
        policy.resend_cooldown_secs,
        DEFAULT_AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS
    );
}

#[test]
fn runtime_email_code_login_normalizers_enforce_boolean_and_positive_ttl() {
    assert_eq!(
        normalize_email_code_login_bool_config_value(AUTH_EMAIL_CODE_LOGIN_ENABLED_KEY, "yes")
            .unwrap(),
        "true"
    );
    assert_eq!(
        normalize_email_code_login_bool_config_value(
            AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK_KEY,
            "off"
        )
        .unwrap(),
        "false"
    );
    assert!(
        normalize_email_code_login_bool_config_value(
            AUTH_EMAIL_CODE_LOGIN_ENABLED_KEY,
            "sometimes"
        )
        .is_err()
    );
    assert_eq!(
        normalize_positive_seconds_config_value(AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY, "60").unwrap(),
        "60"
    );
    assert!(
        normalize_positive_seconds_config_value(AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY, "0").is_err()
    );
}

#[test]
fn runtime_captcha_policy_uses_safe_defaults() {
    let runtime_config = RuntimeConfig::new();
    let policy = RuntimeCaptchaPolicy::from_runtime_config(&runtime_config);

    assert!(!policy.enabled);
    assert_eq!(policy.login_required, DEFAULT_AUTH_CAPTCHA_LOGIN_REQUIRED);
    assert_eq!(
        policy.register_required,
        DEFAULT_AUTH_CAPTCHA_REGISTER_REQUIRED
    );
    assert_eq!(
        policy.invitation_accept_required,
        DEFAULT_AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED
    );
    assert_eq!(
        policy.register_activation_resend_required,
        DEFAULT_AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED
    );
    assert_eq!(policy.ttl_secs, DEFAULT_AUTH_CAPTCHA_TTL_SECS);
    assert_eq!(policy.preset, DEFAULT_AUTH_CAPTCHA_PRESET);
    assert_eq!(policy.length, DEFAULT_AUTH_CAPTCHA_LENGTH);
    assert_eq!(policy.max_attempts, DEFAULT_AUTH_CAPTCHA_MAX_ATTEMPTS);
    assert!(!policy.login_required());
    assert!(!policy.register_required());
    assert!(!policy.invitation_accept_required());
    assert!(!policy.register_activation_resend_required());
}

#[test]
fn runtime_captcha_policy_reads_valid_values() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_CAPTCHA_ENABLED_KEY, "on"));
    runtime_config.apply(config_model(AUTH_CAPTCHA_LOGIN_REQUIRED_KEY, "off"));
    runtime_config.apply(config_model(AUTH_CAPTCHA_REGISTER_REQUIRED_KEY, "yes"));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED_KEY,
        "0",
    ));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED_KEY,
        "1",
    ));
    runtime_config.apply(config_model(AUTH_CAPTCHA_TTL_SECS_KEY, "300"));
    runtime_config.apply(config_model(AUTH_CAPTCHA_PRESET_KEY, "hardened"));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_LENGTH_KEY,
        &MAX_AUTH_CAPTCHA_LENGTH.to_string(),
    ));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_MAX_ATTEMPTS_KEY,
        &MAX_AUTH_CAPTCHA_MAX_ATTEMPTS.to_string(),
    ));

    let policy = RuntimeCaptchaPolicy::from_runtime_config(&runtime_config);

    assert!(policy.enabled);
    assert!(!policy.login_required);
    assert!(policy.register_required);
    assert!(!policy.invitation_accept_required);
    assert!(policy.register_activation_resend_required);
    assert_eq!(policy.ttl_secs, 300);
    assert_eq!(policy.preset, CaptchaRenderPreset::Hardened);
    assert_eq!(policy.length, MAX_AUTH_CAPTCHA_LENGTH);
    assert_eq!(policy.max_attempts, MAX_AUTH_CAPTCHA_MAX_ATTEMPTS);
    assert!(!policy.login_required());
    assert!(policy.register_required());
    assert!(!policy.invitation_accept_required());
    assert!(policy.register_activation_resend_required());
}

#[test]
fn runtime_captcha_policy_rejects_invalid_values_to_defaults() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_CAPTCHA_ENABLED_KEY, "maybe"));
    runtime_config.apply(config_model(AUTH_CAPTCHA_LOGIN_REQUIRED_KEY, "sometimes"));
    runtime_config.apply(config_model(AUTH_CAPTCHA_TTL_SECS_KEY, "0"));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_PRESET_KEY,
        r#"["readable","hardened"]"#,
    ));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_LENGTH_KEY,
        &(MIN_AUTH_CAPTCHA_LENGTH - 1).to_string(),
    ));
    runtime_config.apply(config_model(
        AUTH_CAPTCHA_MAX_ATTEMPTS_KEY,
        &(MAX_AUTH_CAPTCHA_MAX_ATTEMPTS + 1).to_string(),
    ));

    let policy = RuntimeCaptchaPolicy::from_runtime_config(&runtime_config);

    assert!(!policy.enabled);
    assert_eq!(policy.login_required, DEFAULT_AUTH_CAPTCHA_LOGIN_REQUIRED);
    assert_eq!(policy.ttl_secs, DEFAULT_AUTH_CAPTCHA_TTL_SECS);
    assert_eq!(policy.preset, DEFAULT_AUTH_CAPTCHA_PRESET);
    assert_eq!(policy.length, DEFAULT_AUTH_CAPTCHA_LENGTH);
    assert_eq!(policy.max_attempts, DEFAULT_AUTH_CAPTCHA_MAX_ATTEMPTS);
}

#[test]
fn runtime_captcha_normalizers_enforce_boolean_and_ranges() {
    assert_eq!(
        normalize_auth_bool_config_value(AUTH_CAPTCHA_ENABLED_KEY, "yes").unwrap(),
        "true"
    );
    assert_eq!(
        normalize_auth_bool_config_value(AUTH_CAPTCHA_LOGIN_REQUIRED_KEY, "off").unwrap(),
        "false"
    );
    assert!(
        normalize_auth_bool_config_value(AUTH_CAPTCHA_REGISTER_REQUIRED_KEY, "sometimes").is_err()
    );
    assert_eq!(
        normalize_captcha_preset_config_value(r#"["readable"]"#).unwrap(),
        "readable"
    );
    assert_eq!(
        normalize_captcha_preset_config_value("balanced").unwrap(),
        "balanced"
    );
    assert!(normalize_captcha_preset_config_value(r#"[]"#).is_err());
    assert!(normalize_captcha_preset_config_value(r#"["readable","hardened"]"#).is_err());
    assert!(normalize_captcha_preset_config_value(r#"["nope"]"#).is_err());
    assert_eq!(
        normalize_captcha_length_config_value(&MIN_AUTH_CAPTCHA_LENGTH.to_string()).unwrap(),
        MIN_AUTH_CAPTCHA_LENGTH.to_string()
    );
    assert_eq!(
        normalize_captcha_length_config_value(&MAX_AUTH_CAPTCHA_LENGTH.to_string()).unwrap(),
        MAX_AUTH_CAPTCHA_LENGTH.to_string()
    );
    assert!(normalize_captcha_length_config_value("0").is_err());
    assert!(
        normalize_captcha_length_config_value(&(MAX_AUTH_CAPTCHA_LENGTH + 1).to_string()).is_err()
    );
    assert_eq!(
        normalize_captcha_max_attempts_config_value(&MIN_AUTH_CAPTCHA_MAX_ATTEMPTS.to_string())
            .unwrap(),
        MIN_AUTH_CAPTCHA_MAX_ATTEMPTS.to_string()
    );
    assert_eq!(
        normalize_captcha_max_attempts_config_value(&MAX_AUTH_CAPTCHA_MAX_ATTEMPTS.to_string())
            .unwrap(),
        MAX_AUTH_CAPTCHA_MAX_ATTEMPTS.to_string()
    );
    assert!(normalize_captcha_max_attempts_config_value("0").is_err());
    assert!(
        normalize_captcha_max_attempts_config_value(
            &(MAX_AUTH_CAPTCHA_MAX_ATTEMPTS + 1).to_string()
        )
        .is_err()
    );
}
