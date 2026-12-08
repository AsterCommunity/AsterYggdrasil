use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use actix_web::test::TestRequest;
use aster_forge_auth::{CredentialAccount, LoginBackoffKey};
use aster_forge_validation::login::LoginIdentifier;
use aster_yggdrasil_model::types::user::UserRole;

use super::{client_source, find_local_account, login_backoff, parse_identifier};
use crate::config::Config;
use crate::config::auth_runtime::USERNAME_POLICY;
use crate::db::repository::user_repo;
use crate::runtime::AppConfigRuntimeState;

struct TrustState(Arc<Config>);

impl AppConfigRuntimeState for TrustState {
    fn config(&self) -> &Arc<Config> {
        &self.0
    }
}

fn trusting(proxies: &[&str]) -> TrustState {
    let mut config = Config::default();
    config.network_trust.trusted_proxies =
        aster_forge_utils::net::TrustedProxies::parse(proxies).unwrap();
    TrustState(Arc::new(config))
}

fn identifier(input: &str) -> LoginIdentifier {
    LoginIdentifier::parse(input, &USERNAME_POLICY).unwrap()
}

#[test]
fn the_source_ignores_forwarding_headers_from_an_untrusted_peer() {
    let state = trusting(&["10.0.0.1"]);
    let spoofed = TestRequest::default()
        .peer_addr("203.0.113.7:4000".parse().unwrap())
        .insert_header(("X-Forwarded-For", "198.51.100.9"))
        .to_http_request();
    assert_eq!(
        client_source(&state, &spoofed),
        "203.0.113.7".parse::<IpAddr>().unwrap()
    );

    let proxied = TestRequest::default()
        .peer_addr("10.0.0.1:4000".parse().unwrap())
        .insert_header(("X-Forwarded-For", "198.51.100.9"))
        .to_http_request();
    assert_eq!(
        client_source(&state, &proxied),
        "198.51.100.9".parse::<IpAddr>().unwrap()
    );

    let no_peer = TestRequest::default().to_http_request();
    assert_eq!(
        client_source(&state, &no_peer),
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    );
}

#[test]
fn spoofed_headers_cannot_pick_another_bucket() {
    let state = trusting(&[]);
    let key = |forwarded: &str| {
        let req = TestRequest::default()
            .peer_addr("203.0.113.7:4000".parse().unwrap())
            .insert_header(("X-Forwarded-For", forwarded))
            .to_http_request();
        LoginBackoffKey::new(&identifier("alice"), client_source(&state, &req))
    };
    assert!(key("198.51.100.1") == key("198.51.100.2"));
}

#[test]
fn ipv6_sources_in_one_64_share_a_bucket_and_ipv4_sources_do_not() {
    let state = trusting(&[]);
    let key = |peer: &str| {
        let req = TestRequest::default()
            .peer_addr(peer.parse().unwrap())
            .to_http_request();
        LoginBackoffKey::new(&identifier("alice"), client_source(&state, &req))
    };
    assert!(key("[2001:db8:1:2::10]:443") == key("[2001:db8:1:2:ffff::1]:443"));
    assert!(key("[2001:db8:1:2::10]:443") != key("[2001:db8:1:3::10]:443"));
    assert!(key("192.0.2.1:443") != key("192.0.2.2:443"));
}

#[tokio::test]
async fn the_backoff_follows_the_rate_limit_switch() {
    let cache = aster_forge_cache::create_cache(
        &aster_forge_cache::CacheConfig {
            backend: "memory".to_owned(),
            ..Default::default()
        },
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    let time_source: Arc<dyn aster_forge_utils::time::TimeSource> =
        Arc::new(aster_forge_utils::time::SystemClock);
    let mut config = Config::default();
    config.rate_limit.enabled = true;
    assert!(login_backoff(&config.rate_limit, cache.clone(), time_source.clone()).is_enabled());
    config.rate_limit.enabled = false;
    assert!(!login_backoff(&config.rate_limit, cache, time_source).is_enabled());
}

#[tokio::test]
async fn accounts_are_found_by_canonical_username_or_confirmed_email() {
    let db = crate::runtime::test_support::memory_database().await.db;
    let user = user_repo::create(
        &db,
        crate::runtime::test_support::wall_now(),
        "alice-01",
        "alice@example.test",
        "hash",
        UserRole::User,
    )
    .await
    .unwrap();

    let by_name = find_local_account(&db, &identifier("  ALICE-01 "))
        .await
        .unwrap()
        .expect("the canonical username finds the account");
    assert_eq!(by_name.user().id, user.id);
    assert_eq!(by_name.login_key(), "alice-01");
    assert_eq!(by_name.password_hash(), Some("hash"));

    let by_email = find_local_account(&db, &identifier("Alice@Example.TEST"))
        .await
        .unwrap()
        .expect("the canonical address finds the account");
    assert_eq!(by_email.login_key(), "alice@example.test");

    assert!(
        find_local_account(&db, &identifier("bob-01"))
            .await
            .unwrap()
            .is_none()
    );
}

/// The same length limit as the verifier: a name that parses once trimmed is still refused when
/// the input is longer.
#[test]
fn identifiers_over_the_verifiers_limit_are_not_parsed() {
    let padded = |length: usize| format!("{:<length$}", "alice");
    let limit = aster_forge_utils::numbers::u32_to_usize(
        aster_forge_auth::DEFAULT_MAX_IDENTIFIER_BYTES.get(),
        "identifier limit",
    )
    .unwrap();
    assert!(parse_identifier(&padded(limit)).is_some());
    assert!(parse_identifier(&padded(limit + 1)).is_none());
}
