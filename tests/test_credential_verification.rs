//! Every local password path goes through Forge's credential verifier: the
//! login failure backoff is keyed by the canonical identifier and the client
//! source (IPv4 address, IPv6 /64, through trusted proxies only), and web
//! login, Yggdrasil `authenticate` and `signout`, and the external-auth
//! password link share it.

#[macro_use]
mod common;

mod external_auth;

use actix_web::http::StatusCode;
use actix_web::test;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use external_auth::oidc::*;
use serde_json::{Value, json};

/// One web login attempt from `peer` (optionally with an `X-Forwarded-For`).
async fn web_login<S, B>(
    app: &S,
    peer: &str,
    forwarded_for: Option<&str>,
    identifier: &str,
    password: &str,
) -> (StatusCode, String)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let mut req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr(peer.parse().unwrap())
        .set_json(json!({ "identifier": identifier, "password": password }));
    if let Some(forwarded_for) = forwarded_for {
        req = req.insert_header(("X-Forwarded-For", forwarded_for));
    }
    let resp = test::call_service(app, req.to_request()).await;
    let status = resp.status();
    let body: Value = test::read_body_json(resp).await;
    (status, body["code"].as_str().unwrap_or_default().to_owned())
}

/// One Yggdrasil `authserver/<action>` call from `peer`.
async fn ygg_call<S, B>(
    app: &S,
    action: &str,
    peer: &str,
    username: &str,
    password: &str,
) -> StatusCode
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let mut body = json!({ "username": username, "password": password });
    if action == "authenticate" {
        body["agent"] = json!({ "name": "Minecraft", "version": 1 });
    }
    let req = test::TestRequest::post()
        .uri(&format!("/api/yggdrasil/authserver/{action}"))
        .peer_addr(peer.parse().unwrap())
        .set_json(body)
        .to_request();
    test::call_service(app, req).await.status()
}

/// A source that keeps failing against an identifier backs off only itself:
/// the owner signs in from another source on the web and through Yggdrasil.
#[actix_web::test]
async fn a_failing_source_never_locks_the_owner_out_from_another_source() {
    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let attacker = "198.51.100.7:4000";
    let owner = "203.0.113.9:4000";

    for _ in 0..3 {
        let (status, _) = web_login(&app, attacker, None, "admin", "wrong-password").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    // Checked right after the third failure, before any further hash runs,
    // while the first 2 s backoff is certainly open.
    let (status, code) = web_login(&app, attacker, None, "admin", "password1234").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code, AsterErrorCode::RateLimited.as_str());
    assert_eq!(
        ygg_call(&app, "authenticate", attacker, "admin", "password1234").await,
        StatusCode::TOO_MANY_REQUESTS,
        "Yggdrasil shares the source's bucket"
    );
    let (status, _) = web_login(&app, owner, None, "admin", "password1234").await;
    assert_eq!(status, StatusCode::OK, "the owner's source is not affected");
    assert_eq!(
        ygg_call(&app, "authenticate", owner, "admin", "password1234").await,
        StatusCode::OK
    );
}

/// An untrusted peer cannot choose its bucket with `X-Forwarded-For`, while a
/// trusted proxy's forwarded address is the source.
#[actix_web::test]
async fn forwarding_headers_count_only_from_trusted_proxies() {
    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    let mut config = (*state.config).clone();
    config.network_trust.trusted_proxies =
        aster_forge_utils::net::TrustedProxies::parse(&["10.0.0.1"]).unwrap();
    let state = common::rebuild_state(&state, |parts| {
        parts.config = std::sync::Arc::new(config);
    });
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let untrusted = "198.51.100.7:4000";
    for (attempt, spoofed) in ["192.0.2.1", "192.0.2.2", "192.0.2.3"].iter().enumerate() {
        let (status, _) =
            web_login(&app, untrusted, Some(spoofed), "admin", "wrong-password").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {attempt}");
    }
    let (status, _) = web_login(&app, untrusted, Some("192.0.2.4"), "admin", "wrong").await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "spoofed headers from an untrusted peer share the peer's bucket"
    );

    let proxy = "10.0.0.1:4000";
    for _ in 0..3 {
        web_login(&app, proxy, Some("192.0.2.10"), "admin", "wrong-password").await;
    }
    let (status, _) = web_login(&app, proxy, Some("192.0.2.10"), "admin", "x").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _) = web_login(&app, proxy, Some("192.0.2.11"), "admin", "password1234").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "another client behind the trusted proxy has its own bucket"
    );
}

/// Addresses inside one IPv6 /64 share a bucket; another /64 does not.
#[actix_web::test]
async fn ipv6_addresses_in_one_64_share_a_bucket() {
    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    for host in [
        "[2001:db8:1:2::10]:4000",
        "[2001:db8:1:2::11]:4000",
        "[2001:db8:1:2:ffff::1]:4000",
    ] {
        let (status, _) = web_login(&app, host, None, "admin", "wrong-password").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _) = web_login(
        &app,
        "[2001:db8:1:2::99]:4000",
        None,
        "admin",
        "password1234",
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _) = web_login(
        &app,
        "[2001:db8:1:3::10]:4000",
        None,
        "admin",
        "password1234",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// Username case and whitespace variants are one canonical identifier and so
/// one bucket; an address spelled with an accent never reaches the account,
/// even where the column collation would match it.
#[actix_web::test]
async fn identifier_variants_share_one_bucket_and_never_reach_another_account() {
    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let peer = "198.51.100.20:4000";

    for variant in ["Admin", " ADMIN ", "aDmIn"] {
        let (status, _) = web_login(&app, peer, None, variant, "wrong-password").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _) = web_login(&app, peer, None, "admin", "password1234").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    let other = "198.51.100.21:4000";
    let (status, code) = web_login(&app, other, None, "ADMIN@Example.com", "password1234").await;
    assert_eq!(status, StatusCode::OK, "{code}");
    let (status, code) = web_login(&app, other, None, "admín@example.com", "password1234").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{code}");
    assert_eq!(code, AsterErrorCode::AuthCredentialsFailed.as_str());
}

/// An identifier carrying an invisible format character (Unicode Cf: zero-width space, BOM, soft
/// hyphen, bidi override) is refused with the right password, on the web login and on Yggdrasil
/// `authenticate`: it is never stripped into the account's username or address. A refused
/// identifier feeds no bucket, so the owner signs in right after from the same source.
#[actix_web::test]
async fn identifiers_with_format_characters_are_refused_and_feed_no_bucket() {
    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let peer = "198.51.100.40:4000";

    for identifier in [
        "ad\u{200B}min",
        "admin\u{200B}",
        "\u{FEFF}admin",
        "\u{202E}admin",
        "admin\u{200B}@example.com",
        "admin@exa\u{00AD}mple.com",
    ] {
        let (status, code) = web_login(&app, peer, None, identifier, "password1234").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{identifier:?}: {code}");
        assert_eq!(code, AsterErrorCode::AuthCredentialsFailed.as_str());
        assert_eq!(
            ygg_call(&app, "authenticate", peer, identifier, "password1234").await,
            StatusCode::FORBIDDEN,
            "{identifier:?}"
        );
    }

    let (status, code) = web_login(&app, peer, None, "admin", "password1234").await;
    assert_eq!(status, StatusCode::OK, "{code}");
    assert_eq!(
        ygg_call(&app, "authenticate", peer, "admin", "password1234").await,
        StatusCode::OK
    );
}

/// Yggdrasil `signout` checks the password through the verifier too: an
/// unknown identifier and a wrong password answer alike and feed the same
/// bucket as `authenticate`.
#[actix_web::test]
async fn yggdrasil_signout_shares_the_backoff_and_hides_unknown_accounts() {
    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let peer = "198.51.100.30:4000";

    assert_eq!(
        ygg_call(&app, "signout", peer, "nobody-here", "wrong-password").await,
        ygg_call(&app, "signout", peer, "admin", "wrong-password").await
    );
    ygg_call(&app, "signout", peer, "admin", "wrong-password").await;
    ygg_call(&app, "signout", peer, "admin", "wrong-password").await;
    assert_eq!(
        ygg_call(&app, "authenticate", peer, "admin", "password1234").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        ygg_call(
            &app,
            "signout",
            "198.51.100.31:4000",
            "admin",
            "password1234"
        )
        .await,
        StatusCode::NO_CONTENT
    );
}

/// The external-auth password link counts failures in the shared bucket and
/// is refused while it backs off, like the web login; an unknown identifier
/// behaves the same.
#[actix_web::test]
async fn password_link_failures_share_the_login_backoff() {
    let (mock_provider, server) = start_mock_external_auth_provider().await;
    mock_provider.set_subject("backoff-password-link-subject");
    mock_provider.clear_email();

    let (state, _clock) = common::auth::setup_with_login_backoff().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);
    admin_create_user!(
        app,
        admin_token,
        "link-owner",
        "link-owner@example.com",
        "password123"
    );
    let provider_key = create_external_auth_provider_with_key(
        &app,
        &admin_token,
        TestOidcProviderOptions::mock(&mock_provider.issuer),
    )
    .await;
    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let flow_token = oidc_email_required_flow(&resp);

    let mut statuses = Vec::new();
    for identifier in ["link-owner", "link-nobody"] {
        let mut transcript = Vec::new();
        for _ in 0..3 {
            transcript.push(
                link_oidc_with_password(&app, &flow_token, identifier, "wrong-password")
                    .await
                    .status(),
            );
        }
        transcript.push(
            link_oidc_with_password(&app, &flow_token, identifier, "password123")
                .await
                .status(),
        );
        // The link helper's source is 127.0.0.1: the web login from there
        // shares the bucket the link filled. Checked before any further hash
        // runs, while the first 2 s backoff is certainly open.
        let (status, _) = web_login(&app, "127.0.0.1:1", None, identifier, "password123").await;
        transcript.push(status);
        statuses.push(transcript);
    }
    assert_eq!(
        statuses[0],
        [
            StatusCode::UNAUTHORIZED,
            StatusCode::UNAUTHORIZED,
            StatusCode::UNAUTHORIZED,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::TOO_MANY_REQUESTS,
        ]
    );
    assert_eq!(
        statuses[0], statuses[1],
        "unknown identifiers back off alike"
    );
    let (status, _) = web_login(&app, "192.0.2.50:1", None, "link-owner", "password123").await;
    assert_eq!(status, StatusCode::OK);

    server.stop(true).await;
}
