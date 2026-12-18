//! Linking an external account needs a recent sign-in: past Forge's ten-minute window the link
//! page's completion answers `403 auth.recent_sign_in_required`, and once the user confirms it's
//! them with the password (`/auth/reverify`) the same session links.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use aster_forge_mail::testing::MemoryMailSender;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;
use chrono::TimeDelta;
use serde_json::Value;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::{
    TestOidcProviderOptions, configure_oidc_public_site_url,
    create_external_auth_provider_with_key, start_login, start_mock_external_auth_provider,
};

const RETURN_PATH: &str = "/app/account/wardrobe";

/// A manual clock starting at the current system time.
fn manual_clock() -> ManualClock {
    ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    )
}

#[actix_web::test]
async fn a_stale_session_links_once_it_confirms_its_password() {
    let clock = manual_clock();
    let mailbox = MemoryMailSender::default();
    let state = common::setup_with_clock(&clock, mailbox.sender()).await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    // The account that has the provider's address; `register_and_login!` signs in with
    // `password123`.
    let (owner, _) = register_and_login!(app);
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.set_email("test@example.com");
    let mut options = TestOidcProviderOptions::mock(&mock.issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &owner, options).await;

    let sign_in = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &sign_in.state, Some(&sign_in.browser_cookie)).await;
    let pending = flow::link_page_pending(&resp);

    clock.advance(TimeDelta::seconds(601));
    let stale = flow::complete_link(&app, &owner, &sign_in.browser_cookie, &pending).await;
    assert_eq!(stale.status(), 403);
    assert_eq!(
        flow::error_code(stale).await,
        "auth.recent_sign_in_required"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/reverify")
        .insert_header(("Origin", flow::TEST_BROWSER_ORIGIN))
        .insert_header(("Cookie", common::access_cookie_header(&owner)))
        .insert_header(common::csrf_header_for(&owner))
        .set_json(serde_json::json!({ "password": "password123" }))
        .to_request();
    let confirmed = test::call_service(&app, req).await;
    assert_eq!(confirmed.status(), 200);

    let linked = flow::complete_link(&app, &owner, &sign_in.browser_cookie, &pending).await;
    assert_eq!(linked.status(), 200);
    let body: Value = test::read_body_json(linked).await;
    assert_eq!(body["data"]["status"], "linked");
    server.stop(true).await;
}
