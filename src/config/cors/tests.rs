use std::collections::HashMap;

use aster_forge_middleware::cors::{CorsAllowedOrigins, CorsCredentials, CorsGrant};

use super::{CorsOrigins, build_cors_policy};
use crate::config::cors::{
    CORS_ALLOW_CREDENTIALS, CORS_ALLOWED_ORIGINS, CORS_ENABLED, CORS_MAX_AGE_SECS,
};
use crate::config::definitions::CONFIG_REGISTRY;
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::test_support::snapshot;

#[test]
fn origins_are_normalized_sorted_and_deduplicated() {
    let origins: CorsOrigins = r#"[
        " https://B.example.com ",
        "https://a.example.com",
        "https://a.example.com"
    ]"#
    .parse()
    .unwrap();
    assert_eq!(
        origins.to_string(),
        r#"["https://a.example.com","https://b.example.com"]"#
    );
    assert_eq!("[]".parse::<CorsOrigins>().unwrap(), CorsOrigins::default());
    assert_eq!(
        r#"["*"]"#.parse::<CorsOrigins>().unwrap().allowed(),
        &CorsAllowedOrigins::Any
    );
}

#[test]
fn browser_extension_origins_are_accepted() {
    let origins: CorsOrigins = r#"[
        "chrome-extension://ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP",
        "moz-extension://11111111-1111-1111-1111-111111111111",
        "safari-web-extension://example-extension-id"
    ]"#
    .parse()
    .unwrap();
    assert_eq!(
        origins.to_string(),
        r#"["chrome-extension://abcdefghijklmnopabcdefghijklmnop","moz-extension://11111111-1111-1111-1111-111111111111","safari-web-extension://example-extension-id"]"#
    );
}

#[test]
fn wildcards_mixed_with_origins_and_unsupported_origins_are_refused() {
    assert!(r#"["*","https://a.example.com"]"#.parse::<CorsOrigins>().is_err());
    assert!(r#"["ftp://a.example.com"]"#.parse::<CorsOrigins>().is_err());
    assert!(r#"["https://a.example.com/path"]"#.parse::<CorsOrigins>().is_err());
    assert!("https://a.example.com".parse::<CorsOrigins>().is_err());
}

#[test]
fn disabled_cors_admits_no_origin() {
    let policy = build_cors_policy(&snapshot(&[(CORS_ALLOWED_ORIGINS.key(), r#"["*"]"#)])).unwrap();
    assert_eq!(policy.grant, CorsGrant::Disabled);
}

#[test]
fn enabled_cors_reads_every_setting() {
    let policy = build_cors_policy(&snapshot(&[
        (CORS_ENABLED.key(), "true"),
        (CORS_ALLOWED_ORIGINS.key(), r#"["https://a.example.com"]"#),
        (CORS_ALLOW_CREDENTIALS.key(), "true"),
        (CORS_MAX_AGE_SECS.key(), "0"),
    ]))
    .unwrap();
    assert_eq!(
        policy.grant,
        CorsGrant::List {
            origins: vec!["https://a.example.com".to_owned()],
            credentials: CorsCredentials::Allowed,
        }
    );
    assert_eq!(policy.max_age_secs, 0);
}

/// A stored wildcard with credentials is refused: valid key by key, leaking together, so the
/// kernel's policy validation fails the configuration change instead of serving it silently.
#[test]
fn a_stored_wildcard_with_credentials_refuses_the_configuration() {
    let error = build_cors_policy(&snapshot(&[
        (CORS_ENABLED.key(), "true"),
        (CORS_ALLOWED_ORIGINS.key(), r#"["*"]"#),
        (CORS_ALLOW_CREDENTIALS.key(), "true"),
    ]))
    .unwrap_err();
    assert_eq!(error.key(), CORS_ALLOW_CREDENTIALS.key());
    assert_eq!(
        error.to_string(),
        "the stored value of cors_allow_credentials is invalid"
    );
    let chain = format!(
        "{error}: {}; {error:?}",
        std::error::Error::source(&error).expect("the kernel's refusal")
    );
    assert!(
        chain.contains("allows any origin with credentials"),
        "{chain}"
    );
}

/// The old boolean spelling the strict CORS switches never accepted is still refused.
#[test]
fn the_cors_switches_take_only_true_and_false() {
    let error = build_cors_policy(&snapshot(&[(CORS_ENABLED.key(), "yes")])).unwrap_err();
    assert_eq!(error.key(), CORS_ENABLED.key());
}

/// Each side of the wildcard-with-credentials combination is refused on write,
/// given the other side as stored: the check delegates to the kernel's policy
/// validation.
#[test]
fn the_write_checks_refuse_credentials_with_a_wildcard() {
    let credentials_on = CONFIG_REGISTRY.lookup(HashMap::from([(
        CORS_ALLOW_CREDENTIALS.key().to_owned(),
        "true".to_owned(),
    )]));
    assert!(
        CONFIG_REGISTRY
            .normalize_value(&credentials_on, CORS_ALLOWED_ORIGINS.key(), r#"["*"]"#)
            .is_err()
    );
    assert!(
        CONFIG_REGISTRY
            .normalize_value(
                &credentials_on,
                CORS_ALLOWED_ORIGINS.key(),
                r#"["https://a.example.com"]"#
            )
            .is_ok()
    );
    assert!(
        CONFIG_REGISTRY
            .normalize_value(
                &credentials_on,
                CORS_ALLOWED_ORIGINS.key(),
                r#"["https://a.example.com","*"]"#
            )
            .is_err()
    );
    let wildcard = CONFIG_REGISTRY.lookup(HashMap::from([(
        CORS_ALLOWED_ORIGINS.key().to_owned(),
        r#"["*"]"#.to_owned(),
    )]));
    assert!(
        CONFIG_REGISTRY
            .normalize_value(&wildcard, CORS_ALLOW_CREDENTIALS.key(), "true")
            .is_err()
    );
    assert!(
        CONFIG_REGISTRY
            .normalize_value(&wildcard, CORS_ALLOW_CREDENTIALS.key(), "false")
            .is_ok()
    );
}

/// The site's own public origins reach the policy, so its pages pass whatever CORS admits.
#[test]
fn the_public_site_origins_reach_the_policy() {
    let public_site_url = (PUBLIC_SITE_URL.key(), r#"["https://panel.example.com"]"#);
    for values in [
        snapshot(&[public_site_url]),
        snapshot(&[public_site_url, (CORS_ENABLED.key(), "true")]),
    ] {
        let policy = build_cors_policy(&values).unwrap();
        assert_eq!(
            policy.public_origins.as_slice(),
            ["https://panel.example.com".to_owned()]
        );
    }
}
