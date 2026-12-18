#![expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use std::net::IpAddr;

use actix_web::{HttpMessage, HttpRequest, test as actix_test};
use aster_forge_utils::net::TrustedProxies;

use super::{AuditContext, AuditRequestInfo, MAX_AUDIT_USER_AGENT_LEN, bounded_audit_value};

/// A request carrying the `ClientAddress` Forge's middleware resolved for `ip`.
fn request_from(ip: &str, user_agent: Option<&str>) -> HttpRequest {
    let mut builder = actix_test::TestRequest::default();
    if let Some(user_agent) = user_agent {
        builder = builder.insert_header(("User-Agent", user_agent));
    }
    let req = builder.to_http_request();
    let ip: IpAddr = ip.parse().unwrap();
    req.extensions_mut()
        .insert(TrustedProxies::default().client_address(ip, []));
    req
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
    let req = request_from("198.51.100.7", Some(&long_user_agent));

    let info = AuditRequestInfo::from_request(&req);

    assert_eq!(
        info.user_agent.as_deref(),
        Some(&long_user_agent[..MAX_AUDIT_USER_AGENT_LEN])
    );
}

/// The address is the request's `ClientAddress`, never a header the client sent.
#[test]
fn request_info_records_the_resolved_client_address() {
    let req = request_from("198.51.100.7", Some("forge-test-agent"));

    let info = AuditRequestInfo::from_request(&req);

    assert_eq!(info.ip_address.as_deref(), Some("198.51.100.7"));
    assert_eq!(info.user_agent.as_deref(), Some("forge-test-agent"));
}

/// Without the middleware's address the record keeps none, and exactly one ERROR names the
/// missing middleware.
#[test]
fn request_info_without_a_client_address_keeps_none() {
    let req = actix_test::TestRequest::default()
        .peer_addr("198.51.100.7:12345".parse().unwrap())
        .insert_header(("X-Forwarded-For", "203.0.113.9"))
        .to_http_request();
    let logs = aster_forge_logging::test_support::CapturedLogs::new();

    let info = logs.capture(|| AuditRequestInfo::from_request(&req));

    assert_eq!(info.ip_address, None);
    let errors = logs
        .events()
        .into_iter()
        .filter(|event| event.level == aster_forge_logging::Level::Error)
        .collect::<Vec<_>>();
    assert_eq!(errors.len(), 1, "{}", logs.text());
    assert!(errors[0].message.contains("ClientAddressMiddleware"));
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
    let req = request_from("203.0.113.9", Some("forge-context-test"));

    let context = AuditContext::from_request(&req, 7);

    assert_eq!(context.user_id, 7);
    assert_eq!(context.ip_address.as_deref(), Some("203.0.113.9"));
    assert_eq!(context.user_agent.as_deref(), Some("forge-context-test"));
}
