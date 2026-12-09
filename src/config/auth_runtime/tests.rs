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
    AUTH_USER_INVITATION_TTL_SECS_KEY, AuthSettings, CaptchaRenderPreset,
    DEFAULT_AUTH_ACCESS_TOKEN_TTL, DEFAULT_AUTH_ALLOW_USER_REGISTRATION,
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
    DEFAULT_AUTH_REGISTER_ACTIVATION_TTL_SECS, DEFAULT_AUTH_USER_INVITATION_TTL_SECS,
    MAX_AUTH_CAPTCHA_LENGTH, MAX_AUTH_CAPTCHA_MAX_ATTEMPTS, MIN_AUTH_CAPTCHA_LENGTH,
    MIN_AUTH_CAPTCHA_MAX_ATTEMPTS, RuntimeAuthPolicy, RuntimeCaptchaPolicy,
    RuntimeContactVerificationPolicy, RuntimeEmailCodeLoginPolicy,
    normalize_auth_bool_config_value, normalize_bounded, normalize_captcha_length_config_value,
    normalize_captcha_max_attempts_config_value, normalize_captcha_preset_config_value,
    normalize_email_code_login_bool_config_value, user_invitation_lifetime,
};
use crate::config::RuntimeConfig;
use crate::config::definitions::CONFIG_CATEGORY_AUTH_SESSION;
use crate::runtime::test_support::wall_now;
use aster_forge_auth::verification::{CooldownPeriodBounds, TokenTtlBounds};
use aster_forge_auth::{BoundedSetting, TokenLifetimeBounds};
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

    assert_eq!(policy.register_activation_ttl.ttl().as_secs(), 120);
    assert_eq!(policy.contact_change_ttl.ttl().as_secs(), 240);
    assert_eq!(
        policy.password_reset_ttl.ttl().as_secs(),
        DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS
    );
    assert_eq!(policy.resend_cooldown.as_secs(), 30);
    assert_eq!(
        policy.password_reset_request_cooldown.as_secs(),
        DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS
    );
}

#[test]
fn runtime_contact_verification_policy_uses_defaults_when_config_missing() {
    let runtime_config = RuntimeConfig::new();
    let policy = RuntimeContactVerificationPolicy::from_runtime_config(&runtime_config);

    assert_eq!(
        policy.register_activation_ttl.ttl().as_secs(),
        DEFAULT_AUTH_REGISTER_ACTIVATION_TTL_SECS
    );
    assert_eq!(
        policy.contact_change_ttl.ttl().as_secs(),
        DEFAULT_AUTH_CONTACT_CHANGE_TTL_SECS
    );
    assert_eq!(
        policy.password_reset_ttl.ttl().as_secs(),
        DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS
    );
    assert_eq!(
        policy.resend_cooldown.as_secs(),
        DEFAULT_AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
    );
    assert_eq!(
        policy.password_reset_request_cooldown.as_secs(),
        DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS
    );
    assert_eq!(
        user_invitation_lifetime(&runtime_config).ttl().as_secs(),
        DEFAULT_AUTH_USER_INVITATION_TTL_SECS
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
    assert_eq!(
        policy.ttl.ttl().as_secs(),
        DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS
    );
    assert_eq!(
        policy.resend_cooldown.as_secs(),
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
    assert_eq!(policy.ttl.ttl().as_secs(), 1);
    assert_eq!(policy.resend_cooldown.as_secs(), 60);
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
    assert_eq!(
        policy.ttl.ttl().as_secs(),
        DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS
    );
    assert_eq!(
        policy.resend_cooldown.as_secs(),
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
        normalize_bounded::<TokenTtlBounds>(AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY, "60").unwrap(),
        "60"
    );
    assert!(normalize_bounded::<TokenTtlBounds>(AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY, "0").is_err());
}

/// The bounded settings take Forge's ranges on save: 1 second to 365 days for a token
/// lifetime, 1 second to 30 days for a verification lifetime and 1 second to one day for a
/// cooldown, all inclusive; anything outside, a value beyond `u32` included, is refused rather
/// than clamped, and the error names the key and the range, never the value.
#[test]
fn bounded_settings_take_forge_ranges_on_save() {
    fn check<S: BoundedSetting>(key: &str) {
        let normalize = |value: &str| normalize_bounded::<S>(key, value);
        assert_eq!(normalize(" 1 ").unwrap(), "1");
        assert_eq!(normalize(&S::MAX.to_string()).unwrap(), S::MAX.to_string());
        // A number outside the range names the range.
        for refused in ["0", &(u64::from(S::MAX) + 1).to_string()] {
            let message = normalize(refused).unwrap_err().message().to_owned();
            assert!(message.contains(key), "{refused}: {message}");
            assert!(
                message.contains(&S::MAX.to_string()),
                "{refused}: {message}"
            );
        }
        // Anything else, a value beyond 32 bits included, is not a whole number for Forge.
        for refused in [u64::MAX.to_string(), "-1".to_owned(), "soon".to_owned()] {
            let message = normalize(&refused).unwrap_err().message().to_owned();
            assert!(message.contains(key), "{refused}: {message}");
            assert!(message.contains("whole number"), "{refused}: {message}");
            assert!(!message.contains(&refused), "{refused}: {message}");
        }
    }
    check::<TokenLifetimeBounds>(AUTH_ACCESS_TOKEN_TTL_SECS_KEY);
    check::<TokenTtlBounds>(AUTH_PASSWORD_RESET_TTL_SECS_KEY);
    check::<CooldownPeriodBounds>(AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY);
}

/// A value outside its range that arrives while the instance runs keeps the last valid one;
/// removing the key returns to the default. Nothing is clamped.
#[test]
fn out_of_range_values_keep_the_last_valid_one() {
    let runtime_config = RuntimeConfig::new();
    runtime_config.apply(config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "120"));
    runtime_config.apply(config_model(AUTH_PASSWORD_RESET_TTL_SECS_KEY, "600"));
    runtime_config.apply(config_model(AUTH_USER_INVITATION_TTL_SECS_KEY, "7200"));
    runtime_config.apply(config_model(
        AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY,
        "90",
    ));
    for invalid in ["0", "-1", "abc", "31536001"] {
        runtime_config.apply(config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, invalid));
    }
    runtime_config.apply(config_model(AUTH_PASSWORD_RESET_TTL_SECS_KEY, "2592001"));
    runtime_config.apply(config_model(AUTH_USER_INVITATION_TTL_SECS_KEY, "2592001"));
    runtime_config.apply(config_model(
        AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY,
        "172800",
    ));

    assert_eq!(
        RuntimeAuthPolicy::from_runtime_config(&runtime_config)
            .access_token_ttl
            .as_secs(),
        120
    );
    let policy = RuntimeContactVerificationPolicy::from_runtime_config(&runtime_config);
    assert_eq!(policy.password_reset_ttl.ttl().as_secs(), 600);
    assert_eq!(policy.password_reset_request_cooldown.as_secs(), 90);
    assert_eq!(
        user_invitation_lifetime(&runtime_config).ttl().as_secs(),
        7200
    );

    runtime_config.remove(AUTH_PASSWORD_RESET_TTL_SECS_KEY);
    assert_eq!(
        RuntimeContactVerificationPolicy::from_runtime_config(&runtime_config)
            .password_reset_ttl
            .ttl()
            .as_secs(),
        DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS
    );
}

/// A stored value outside its range refuses startup and names every such key, never the
/// stored value; valid and missing values start.
#[test]
fn stored_values_out_of_range_refuse_startup() {
    assert_eq!(
        AuthSettings::from_stored(&[
            config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "900"),
            config_model(AUTH_PASSWORD_RESET_TTL_SECS_KEY, "3600"),
        ])
        .unwrap(),
        AuthSettings::default()
    );

    let error = AuthSettings::from_stored(&[
        config_model(AUTH_ACCESS_TOKEN_TTL_SECS_KEY, "0"),
        config_model(AUTH_REFRESH_TOKEN_TTL_SECS_KEY, "99999999999"),
        config_model(AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY, "172800"),
        config_model(AUTH_CONTACT_CHANGE_TTL_SECS_KEY, "600"),
    ])
    .unwrap_err();
    let message = error.message();
    for key in [
        AUTH_ACCESS_TOKEN_TTL_SECS_KEY,
        AUTH_REFRESH_TOKEN_TTL_SECS_KEY,
        AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY,
    ] {
        assert!(message.contains(key), "{key}: {message}");
    }
    assert!(
        !message.contains(AUTH_CONTACT_CHANGE_TTL_SECS_KEY),
        "{message}"
    );
    assert!(!message.contains("99999999999"), "{message}");
    assert!(!message.contains("172800"), "{message}");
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
