#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use aster_forge_config::system::SystemConfigEntry;
use aster_forge_logging::test_support::CapturedLogs;

use super::{LINK_SWITCHES, check_admin_write, unreachable_link_switches};
use crate::config::RuntimeConfig;
use crate::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED;
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use crate::config::setting_error::{SettingValueError, SettingValueProblem};
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::test_support::entry;

const SITE: &str = r#"["https://skins.example.org"]"#;

/// Stored rows with mail delivery configured (a link switch is a mail-only switch too, see
/// `crate::config::mail_only`), plus `rows`.
fn stored(rows: &[(&str, &str)]) -> Vec<SystemConfigEntry> {
    [
        (MAIL_SMTP_HOST.key(), "smtp.example.com"),
        (MAIL_FROM_ADDRESS.key(), "noreply@example.com"),
    ]
    .iter()
    .chain(rows)
    .map(|(key, value)| entry(key, value))
    .collect()
}

fn lookup(rows: &[(&str, &str)]) -> RuntimeConfig {
    RuntimeConfig::load_at_startup(stored(rows)).expect("the settings load")
}

/// The refusal of a write: the refused setting and the rule it broke.
fn refused_setting(result: aster_forge_config::Result<()>) -> SettingValueError {
    let refused = result.expect_err("the write is refused");
    std::error::Error::source(&refused)
        .and_then(|source| source.downcast_ref::<SettingValueError>())
        .unwrap_or_else(|| panic!("a setting value refusal: {refused:?}"))
        .clone()
}

#[test]
fn a_link_switch_is_not_turned_on_without_a_public_site_url() {
    let config = lookup(&[]);
    let refused = refused_setting(check_admin_write(
        &**config.values(),
        AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "true",
    ));
    assert_eq!(
        refused,
        SettingValueError::new(
            AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            SettingValueProblem::NeedsPublicSiteUrl
        )
    );
    // Off is always fine, and on is fine with a public site URL.
    check_admin_write(
        &**config.values(),
        AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "false",
    )
    .expect("turning it off");
    let with_site = lookup(&[(PUBLIC_SITE_URL.key(), SITE)]);
    check_admin_write(
        &**with_site.values(),
        AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "true",
    )
    .expect("turning it on with a public site URL");
}

#[test]
fn the_public_site_url_is_not_cleared_while_a_link_switch_is_on() {
    let config = lookup(&[
        (PUBLIC_SITE_URL.key(), SITE),
        (AUTH_REGISTER_ACTIVATION_ENABLED.key(), "true"),
    ]);
    let refused = refused_setting(check_admin_write(
        &**config.values(),
        PUBLIC_SITE_URL.key(),
        "[]",
    ));
    assert_eq!(
        refused,
        SettingValueError::new(
            PUBLIC_SITE_URL.key(),
            SettingValueProblem::LinkSwitchOn {
                switch: AUTH_REGISTER_ACTIVATION_ENABLED.key()
            }
        )
    );
    // Another URL is fine, and clearing it is fine once the switch is off.
    check_admin_write(
        &**config.values(),
        PUBLIC_SITE_URL.key(),
        r#"["https://other.example.org"]"#,
    )
    .expect("changing the URL");
    let off = lookup(&[(PUBLIC_SITE_URL.key(), SITE)]);
    check_admin_write(&**off.values(), PUBLIC_SITE_URL.key(), "[]").expect("clearing it");
}

#[test]
fn every_link_switch_is_a_registered_switch() {
    for switch in LINK_SWITCHES {
        assert!(
            CONFIG_REGISTRY.contains_key(switch.key()),
            "{}",
            switch.key()
        );
    }
}

fn errors(logs: &CapturedLogs) -> Vec<aster_forge_logging::test_support::CapturedEvent> {
    logs.events()
        .into_iter()
        .filter(|event| event.level == aster_forge_logging::Level::Error)
        .collect()
}

#[test]
fn a_stored_link_switch_without_a_public_site_url_starts_with_an_error() {
    let logs = CapturedLogs::new();
    let config = logs
        .capture(|| {
            RuntimeConfig::load_at_startup(stored(&[(
                AUTH_REGISTER_ACTIVATION_ENABLED.key(),
                "true",
            )]))
        })
        .expect("the site starts");

    assert_eq!(
        unreachable_link_switches(&**config.values()),
        vec![AUTH_REGISTER_ACTIVATION_ENABLED.key()]
    );
    let logged = errors(&logs);
    assert_eq!(logged.len(), 1, "{}", logs.text());
    assert_eq!(
        logged[0].field("setting"),
        Some(AUTH_REGISTER_ACTIVATION_ENABLED.key())
    );
    assert_eq!(logged[0].field("missing"), Some(PUBLIC_SITE_URL.key()));
    assert!(
        logged[0].message.contains("password reset"),
        "{}",
        logs.text()
    );

    // With a public site URL, or the switch off, nothing is logged.
    let quiet = CapturedLogs::new();
    quiet.capture(|| {
        RuntimeConfig::load_at_startup(stored(&[
            (AUTH_REGISTER_ACTIVATION_ENABLED.key(), "true"),
            (PUBLIC_SITE_URL.key(), SITE),
        ]))
        .expect("the site starts");
        RuntimeConfig::load_at_startup(Vec::new()).expect("the site starts");
    });
    assert!(errors(&quiet).is_empty(), "{}", quiet.text());
}
