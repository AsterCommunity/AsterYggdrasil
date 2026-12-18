use std::collections::HashMap;

use aster_forge_config::ConfigCoreError;

use super::MAIL_ONLY_SWITCHES;
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use crate::errors::AsterError;

/// Stored rows with mail delivery configured, plus `extra`.
fn with_mail(extra: &[(&str, &str)]) -> HashMap<String, String> {
    let mut rows = HashMap::from([
        (
            MAIL_SMTP_HOST.key().to_owned(),
            "smtp.example.com".to_owned(),
        ),
        (
            MAIL_FROM_ADDRESS.key().to_owned(),
            "noreply@example.com".to_owned(),
        ),
    ]);
    rows.extend(
        extra
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
    );
    rows
}

/// Stored rows `pairs`, mail delivery not configured.
fn rows(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn write(rows: HashMap<String, String>, key: &str, value: &str) -> Result<(), ConfigCoreError> {
    CONFIG_REGISTRY
        .normalize_value(&CONFIG_REGISTRY.lookup(rows), key, value)
        .map(drop)
}

#[test]
fn a_mail_only_switch_is_refused_on_while_mail_is_not_configured() {
    for switch in MAIL_ONLY_SWITCHES {
        let error = write(rows(&[]), switch.key(), "true").unwrap_err();
        let message = AsterError::from(error).to_string();
        assert!(message.contains(switch.key()), "{message}");
        assert!(message.contains("mail_smtp_host"), "{message}");
        assert!(message.contains("mail_from_address"), "{message}");
        // Half a configuration is not a configuration.
        assert!(
            write(
                rows(&[(MAIL_SMTP_HOST.key(), "smtp.example.com")]),
                switch.key(),
                "true"
            )
            .is_err()
        );
    }
}

#[test]
fn a_mail_only_switch_may_be_on_with_mail_and_always_off() {
    for switch in MAIL_ONLY_SWITCHES {
        write(with_mail(&[]), switch.key(), "true").unwrap();
        write(rows(&[]), switch.key(), "false").unwrap();
    }
}

#[test]
fn mail_cannot_be_unconfigured_while_a_mail_only_switch_is_on() {
    for switch in MAIL_ONLY_SWITCHES {
        for setting in [MAIL_SMTP_HOST.key(), MAIL_FROM_ADDRESS.key()] {
            let error = write(with_mail(&[(switch.key(), "true")]), setting, "").unwrap_err();
            let message = AsterError::from(error).to_string();
            assert!(message.contains(setting), "{message}");
            assert!(message.contains(switch.key()), "{message}");
        }
    }
}

#[test]
fn mail_may_be_unconfigured_or_changed_while_the_switches_are_off_or_it_stays_configured() {
    for setting in [MAIL_SMTP_HOST.key(), MAIL_FROM_ADDRESS.key()] {
        write(with_mail(&[]), setting, "").unwrap();
    }
    for switch in MAIL_ONLY_SWITCHES {
        let on = with_mail(&[(switch.key(), "true")]);
        write(on.clone(), MAIL_SMTP_HOST.key(), "mail.example.org").unwrap();
        write(on, MAIL_FROM_ADDRESS.key(), "team@example.org").unwrap();
    }
}

/// A stored combination the rule refuses (written before it existed) refuses startup with the
/// key: the upgrade migration turns such a switch off first.
#[test]
fn startup_refuses_a_stored_switch_on_without_mail() {
    let error =
        crate::config::RuntimeConfig::load_at_startup(vec![crate::config::test_support::entry(
            crate::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        )])
        .err()
        .expect("refused");
    assert!(
        error
            .to_string()
            .contains("auth_register_activation_enabled"),
        "{error}"
    );
}
