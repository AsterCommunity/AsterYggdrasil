use std::sync::Arc;

use actix_web::test as actix_test;
use aster_forge_utils::net::TrustedProxies;

use super::{AuditContext, AuditRequestInfo, MAX_AUDIT_USER_AGENT_LEN, bounded_audit_value};
use crate::config::Config;
use crate::runtime::AppConfigRuntimeState;

/// The only capability the audit context reads: the static configuration.
struct ConfigOnly(Arc<Config>);

impl AppConfigRuntimeState for ConfigOnly {
    fn config(&self) -> &Arc<Config> {
        &self.0
    }
}

/// A configuration that trusts the proxies in 10.0.0.0/8.
fn behind_proxies() -> ConfigOnly {
    let mut config = Config::default();
    config.network_trust.trusted_proxies = TrustedProxies::parse(&["10.0.0.0/8"]).unwrap();
    ConfigOnly(Arc::new(config))
}

#[test]
fn system_context_has_reserved_system_user_without_request_metadata() {
    let context = AuditContext::system();
    assert_eq!(context.user_id, 0);
    assert_eq!(context.ip_address, None);
    assert_eq!(context.user_agent, None);
}

#[test]
fn bounded_audit_value_truncates_without_splitting_utf8() {
    assert_eq!(bounded_audit_value("abcdef", 3), "abc");
    assert_eq!(bounded_audit_value("abcdef", 0), "");
    assert_eq!(bounded_audit_value("猫猫猫", 4), "猫");
    assert_eq!(bounded_audit_value("猫猫猫", "猫猫猫".len()), "猫猫猫");
}

#[test]
fn request_info_truncates_user_agent() {
    let long_user_agent = "a".repeat(MAX_AUDIT_USER_AGENT_LEN + 32);
    let req = actix_test::TestRequest::default()
        .peer_addr("198.51.100.7:12345".parse().unwrap())
        .insert_header(("User-Agent", long_user_agent.as_str()))
        .to_http_request();

    let info = AuditRequestInfo::from_request(&behind_proxies(), &req);

    assert_eq!(
        info.user_agent.as_deref(),
        Some(&long_user_agent[..MAX_AUDIT_USER_AGENT_LEN])
    );
}

#[test]
fn request_info_uses_peer_when_forwarded_header_is_absent() {
    let req = actix_test::TestRequest::default()
        .peer_addr("198.51.100.7:12345".parse().unwrap())
        .insert_header(("User-Agent", "forge-test-agent"))
        .to_http_request();

    let info = AuditRequestInfo::from_request(&behind_proxies(), &req);

    assert_eq!(info.ip_address.as_deref(), Some("198.51.100.7"));
    assert_eq!(info.user_agent.as_deref(), Some("forge-test-agent"));
}

#[test]
fn request_info_ignores_forwarded_header_from_untrusted_peer() {
    let req = actix_test::TestRequest::default()
        .peer_addr("198.51.100.7:12345".parse().unwrap())
        .insert_header(("X-Forwarded-For", "203.0.113.9"))
        .to_http_request();

    let info = AuditRequestInfo::from_request(&behind_proxies(), &req);

    assert_eq!(info.ip_address.as_deref(), Some("198.51.100.7"));
}

#[test]
fn request_info_uses_forwarded_address_from_trusted_proxy() {
    let req = actix_test::TestRequest::default()
        .peer_addr("10.0.0.5:12345".parse().unwrap())
        .insert_header(("X-Forwarded-For", "203.0.113.9"))
        .to_http_request();

    let info = AuditRequestInfo::from_request(&behind_proxies(), &req);

    assert_eq!(info.ip_address.as_deref(), Some("203.0.113.9"));
}

#[test]
fn request_info_to_context_preserves_metadata_for_user() {
    let info = AuditRequestInfo {
        ip_address: Some("203.0.113.8".to_string()),
        user_agent: Some("forge-test-agent".to_string()),
    };

    let context = info.to_context(42);

    assert_eq!(context.user_id, 42);
    assert_eq!(context.ip_address.as_deref(), Some("203.0.113.8"));
    assert_eq!(context.user_agent.as_deref(), Some("forge-test-agent"));
}

#[test]
fn context_from_request_combines_request_metadata_and_user_id() {
    let req = actix_test::TestRequest::default()
        .peer_addr("203.0.113.9:12345".parse().unwrap())
        .insert_header(("User-Agent", "forge-context-test"))
        .to_http_request();

    let context = AuditContext::from_request(&behind_proxies(), &req, 7);

    assert_eq!(context.user_id, 7);
    assert_eq!(context.ip_address.as_deref(), Some("203.0.113.9"));
    assert_eq!(context.user_agent.as_deref(), Some("forge-context-test"));
}
