use std::collections::BTreeMap;

use aster_forge_auth::captcha::CaptchaRequirement;
use aster_forge_captcha::CaptchaRenderPreset;

use super::{
    RuntimeAuthPolicy, RuntimeEmailCodeLoginPolicy, captcha_policy, captcha_policy_with_pending,
};
use crate::config::auth_runtime::{
    AUTH_ALLOW_USER_REGISTRATION, AUTH_CAPTCHA_ENABLED, AUTH_CAPTCHA_LENGTH, AUTH_CAPTCHA_PRESET,
    AUTH_CAPTCHA_TTL_SECS, AUTH_EMAIL_CODE_LOGIN_TTL_SECS, AUTH_EXTERNAL_FIRST_PASSWORD_REQUIRED,
    AUTH_REGISTER_ACTIVATION_ENABLED,
};
use crate::config::test_support::snapshot;

#[test]
fn the_auth_policy_has_the_declared_defaults() {
    let policy = RuntimeAuthPolicy::build(&snapshot(&[])).unwrap();
    assert_eq!(
        policy,
        RuntimeAuthPolicy {
            allow_user_registration: true,
            passkey_login_enabled: true,
            register_activation_enabled: false,
            external_first_password_required: true,
        }
    );
}

#[test]
fn the_auth_policy_reads_the_stored_switches() {
    let policy = RuntimeAuthPolicy::build(&snapshot(&[
        (AUTH_ALLOW_USER_REGISTRATION.key(), "off"),
        (AUTH_REGISTER_ACTIVATION_ENABLED.key(), "true"),
        (AUTH_EXTERNAL_FIRST_PASSWORD_REQUIRED.key(), "false"),
    ]))
    .unwrap();
    assert!(!policy.allow_user_registration);
    assert!(policy.register_activation_enabled);
    assert!(!policy.external_first_password_required);
}

/// A stored value that does not parse is refused with its key, never its text.
#[test]
fn a_stored_value_that_does_not_parse_is_refused_by_key() {
    let error = RuntimeAuthPolicy::build(&snapshot(&[(
        AUTH_ALLOW_USER_REGISTRATION.key(),
        "maybe-later",
    )]))
    .unwrap_err();
    assert_eq!(error.key(), AUTH_ALLOW_USER_REGISTRATION.key());
    assert!(!format!("{error} {error:?}").contains("maybe-later"));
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
fn the_captcha_length_is_bounded() {
    for (value, accepted) in [("3", false), ("4", true), ("8", true), ("9", false)] {
        let result = captcha_policy(&snapshot(&[(AUTH_CAPTCHA_LENGTH.key(), value)]));
        assert_eq!(result.is_ok(), accepted, "{value}");
    }
}

/// A preview takes the pending values and keeps every value the admin did not submit.
#[test]
fn pending_values_replace_only_the_keys_they_name() {
    let stored = snapshot(&[(AUTH_CAPTCHA_TTL_SECS.key(), "90")]);
    let pending = BTreeMap::from([
        (AUTH_CAPTCHA_ENABLED.key().to_owned(), "true".to_owned()),
        (AUTH_CAPTCHA_PRESET.key().to_owned(), "hardened".to_owned()),
    ]);
    let preview = captcha_policy_with_pending(&stored, &pending).unwrap();
    assert!(preview.enabled);
    assert_eq!(preview.image.preset, CaptchaRenderPreset::Hardened);
    assert_eq!(preview.ttl.as_secs(), 90);
    assert!(preview.requires(CaptchaRequirement::Login));
}

#[test]
fn a_pending_value_that_does_not_parse_is_refused() {
    let pending = BTreeMap::from([(AUTH_CAPTCHA_LENGTH.key().to_owned(), "12".to_owned())]);
    let error = captcha_policy_with_pending(&snapshot(&[]), &pending).unwrap_err();
    assert_eq!(error.key(), AUTH_CAPTCHA_LENGTH.key());
}
