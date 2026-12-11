use std::collections::BTreeMap;

use super::{
    CaptchaRenderPreset, RuntimeAuthPolicy, RuntimeCaptchaPolicy, RuntimeContactVerificationPolicy,
    RuntimeEmailCodeLoginPolicy,
};
use crate::config::auth_runtime::{
    AUTH_ALLOW_USER_REGISTRATION, AUTH_CAPTCHA_ENABLED, AUTH_CAPTCHA_LENGTH, AUTH_CAPTCHA_PRESET,
    AUTH_CAPTCHA_TTL_SECS, AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS, AUTH_COOKIE_SECURE,
    AUTH_EMAIL_CODE_LOGIN_TTL_SECS, AUTH_PASSWORD_RESET_TTL_SECS, AUTH_REGISTER_ACTIVATION_ENABLED,
};
use crate::config::test_support::snapshot;

#[test]
fn the_auth_policy_has_the_declared_defaults() {
    let policy = RuntimeAuthPolicy::build(&snapshot(&[])).unwrap();
    assert_eq!(
        policy,
        RuntimeAuthPolicy {
            cookie_secure: true,
            allow_user_registration: true,
            passkey_login_enabled: true,
            register_activation_enabled: false,
        }
    );
}

#[test]
fn the_auth_policy_reads_the_stored_switches() {
    let policy = RuntimeAuthPolicy::build(&snapshot(&[
        (AUTH_COOKIE_SECURE.key(), "false"),
        (AUTH_ALLOW_USER_REGISTRATION.key(), "off"),
        (AUTH_REGISTER_ACTIVATION_ENABLED.key(), "true"),
    ]))
    .unwrap();
    assert!(!policy.cookie_secure);
    assert!(!policy.allow_user_registration);
    assert!(policy.register_activation_enabled);
}

/// A stored value that does not parse is refused with its key, never its text.
#[test]
fn a_stored_value_that_does_not_parse_is_refused_by_key() {
    let error = RuntimeAuthPolicy::build(&snapshot(&[(AUTH_COOKIE_SECURE.key(), "maybe-later")]))
        .unwrap_err();
    assert_eq!(error.key(), AUTH_COOKIE_SECURE.key());
    assert!(!format!("{error} {error:?}").contains("maybe-later"));
}

/// The pre-adoption fixture stores 30 days for the verification lifetimes and 1 second for the
/// cooldowns (MANIFEST §13): both still parse.
#[test]
fn the_pre_adoption_lifetimes_still_parse() {
    let policy = RuntimeContactVerificationPolicy::build(&snapshot(&[
        (AUTH_PASSWORD_RESET_TTL_SECS.key(), "2592000"),
        (AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS.key(), "1"),
    ]))
    .unwrap();
    assert_eq!(policy.password_reset_ttl_secs, 2_592_000);
    assert_eq!(policy.resend_cooldown_secs, 1);
    assert_eq!(policy.register_activation_ttl_secs, 86_400);
}

#[test]
fn a_lifetime_beyond_thirty_days_is_refused() {
    let error = RuntimeEmailCodeLoginPolicy::build(&snapshot(&[(
        AUTH_EMAIL_CODE_LOGIN_TTL_SECS.key(),
        "2592001",
    )]))
    .unwrap_err();
    assert_eq!(error.key(), AUTH_EMAIL_CODE_LOGIN_TTL_SECS.key());
}

#[test]
fn the_captcha_preset_reads_names_and_legacy_single_item_arrays() {
    assert_eq!(
        " hardened ".parse::<CaptchaRenderPreset>(),
        Ok(CaptchaRenderPreset::Hardened)
    );
    assert_eq!(
        r#"["readable"]"#.parse::<CaptchaRenderPreset>(),
        Ok(CaptchaRenderPreset::Readable)
    );
    assert!("extreme".parse::<CaptchaRenderPreset>().is_err());
    assert_eq!(CaptchaRenderPreset::Balanced.to_string(), "balanced");
}

#[test]
fn the_captcha_length_is_bounded() {
    for (value, accepted) in [("3", false), ("4", true), ("8", true), ("9", false)] {
        let result = RuntimeCaptchaPolicy::build(&snapshot(&[(AUTH_CAPTCHA_LENGTH.key(), value)]));
        assert_eq!(result.is_ok(), accepted, "{value}");
    }
}

/// A preview takes the pending values and keeps every value the admin did not submit.
#[test]
fn pending_values_replace_only_the_keys_they_name() {
    let stored =
        RuntimeCaptchaPolicy::build(&snapshot(&[(AUTH_CAPTCHA_TTL_SECS.key(), "90")])).unwrap();
    let pending = BTreeMap::from([
        (AUTH_CAPTCHA_ENABLED.key().to_owned(), "true".to_owned()),
        (AUTH_CAPTCHA_PRESET.key().to_owned(), "hardened".to_owned()),
    ]);
    let preview = stored.with_pending(&pending).unwrap();
    assert!(preview.enabled);
    assert_eq!(preview.preset, CaptchaRenderPreset::Hardened);
    assert_eq!(preview.ttl_secs, 90);
    assert!(preview.login_required());
}

#[test]
fn a_pending_value_that_does_not_parse_is_refused() {
    let stored = RuntimeCaptchaPolicy::build(&snapshot(&[])).unwrap();
    let pending = BTreeMap::from([(AUTH_CAPTCHA_LENGTH.key().to_owned(), "12".to_owned())]);
    let error = stored.with_pending(&pending).unwrap_err();
    assert_eq!(error.key(), AUTH_CAPTCHA_LENGTH.key());
}
