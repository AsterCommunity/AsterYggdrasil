use aster_forge_config::system::ConfigSource;
use aster_yggdrasil_model::types::audit::AuditAction;

use super::RuntimeConfig;
use crate::config::audit::AUDIT_LOG_ENABLED;
use crate::config::auth_runtime::AUTH_ACCESS_TOKEN_TTL_SECS;
use crate::config::branding::BRANDING_TITLE;
use crate::config::branding::DEFAULT_BRANDING_TITLE;
use crate::config::cors::{CORS_ALLOW_CREDENTIALS, CORS_ALLOWED_ORIGINS, CORS_ENABLED};
use crate::config::mail::MAIL_SMTP_PORT;
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::test_support::entry;

#[test]
fn an_empty_table_loads_the_declared_defaults() {
    let config = RuntimeConfig::load_at_startup(Vec::new()).unwrap();
    assert_eq!(config.branding().title, DEFAULT_BRANDING_TITLE.as_str());
    assert!(config.audit_log().should_record(AuditAction::ConfigUpdate));
    assert!(config.public_site_origins().as_slice().is_empty());
    assert_eq!(
        AUTH_ACCESS_TOKEN_TTL_SECS
            .read(&**config.values())
            .unwrap()
            .as_secs(),
        900
    );
}

/// A stored value its setting refuses refuses startup, naming the key, never the value.
#[test]
fn a_refused_stored_value_refuses_startup_by_key() {
    let error = RuntimeConfig::load_at_startup(vec![entry(MAIL_SMTP_PORT.key(), "port-70000")])
        .err()
        .unwrap();
    let message = error.to_string();
    assert!(message.contains(MAIL_SMTP_PORT.key()), "{message}");
    assert!(!message.contains("port-70000"), "{message}");
}

/// The startup check runs the write checks too: a stored combination a write is refused
/// with refuses startup.
#[test]
fn a_stored_combination_the_write_check_refuses_refuses_startup() {
    let error = RuntimeConfig::load_at_startup(vec![
        entry(CORS_ENABLED.key(), "true"),
        entry(CORS_ALLOWED_ORIGINS.key(), r#"["*"]"#),
        entry(CORS_ALLOW_CREDENTIALS.key(), "true"),
    ])
    .err()
    .unwrap();
    assert!(error.to_string().contains("cors_"), "{error}");
}

/// A custom row (not a registered setting) is not checked.
#[test]
fn custom_rows_are_not_checked() {
    let mut custom = entry("custom.banner", "anything goes");
    custom.source = ConfigSource::Custom;
    RuntimeConfig::load_at_startup(vec![custom]).unwrap();
}

/// A reload into the cache reaches the derived values on their next read.
#[test]
fn derived_values_follow_the_cache() {
    let config =
        RuntimeConfig::load_at_startup(vec![entry(BRANDING_TITLE.key(), "First")]).unwrap();
    assert_eq!(config.branding().title, "First");
    config.values().apply(entry(BRANDING_TITLE.key(), "Second"));
    config
        .values()
        .apply(entry(AUDIT_LOG_ENABLED.key(), "false"));
    assert_eq!(config.branding().title, "Second");
    assert!(!config.audit_log().should_record(AuditAction::ConfigUpdate));
    config.values().remove(BRANDING_TITLE.key());
    assert_eq!(config.branding().title, DEFAULT_BRANDING_TITLE.as_str());
}

/// While running, a refused value keeps the last good derived value.
#[test]
fn a_refused_value_while_running_keeps_the_last_good_value() {
    let origin = r#"["https://skins.example.com"]"#;
    let config =
        RuntimeConfig::load_at_startup(vec![entry(PUBLIC_SITE_URL.key(), origin)]).unwrap();
    config
        .values()
        .apply(entry(PUBLIC_SITE_URL.key(), r#"["ftp://nope"]"#));
    assert_eq!(
        config.public_site_origins().as_slice(),
        ["https://skins.example.com"]
    );
}
