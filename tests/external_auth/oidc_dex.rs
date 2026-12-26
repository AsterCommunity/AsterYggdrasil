//! End-to-end OIDC sign-in against a real Dex container: discovery, JWKS, the authorization
//! code and the token exchange, through the routes with the starting browser's cookie.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::test;
use aster_yggdrasil::types::external_auth::ExternalAuthAccountCreation;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::{
    DEX_TEST_IMAGE_TAG, DEX_TEST_USER_EMAIL, DEX_TEST_USER_SUBJECT, TestOidcProviderOptions,
    complete_dex_password_login, configure_oidc_public_site_url,
    create_external_auth_provider_with_key, dex_config, reserve_localhost_port,
    wait_for_dex_discovery,
};

const RETURN_PATH: &str = "/app/account/wardrobe";

#[actix_web::test]
async fn dex_authorization_code_sign_in() {
    use testcontainers::{
        GenericImage, ImageExt,
        core::{IntoContainerPort, WaitFor},
        runners::AsyncRunner,
    };

    let (dex_port, listener) = reserve_localhost_port();
    let dex_issuer = format!("http://127.0.0.1:{dex_port}");
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state);
    let (admin, _) = register_and_login!(app);
    let mut options = TestOidcProviderOptions::mock(&dex_issuer);
    options.account_creation = ExternalAuthAccountCreation::Immediate;
    options.authoritative_domains = vec!["example.com".to_string()];
    let key = create_external_auth_provider_with_key(&app, &admin, options).await;

    let config = dex_config(&dex_issuer);
    drop(listener);
    let _container = GenericImage::new("ghcr.io/dexidp/dex", DEX_TEST_IMAGE_TAG)
        .with_wait_for(WaitFor::message_on_either_std("listening on"))
        .with_mapped_port(dex_port, 5556.tcp())
        .with_copy_to("/etc/dex/config.aster-test.yaml", config.into_bytes())
        .with_cmd(["dex", "serve", "/etc/dex/config.aster-test.yaml"])
        .start()
        .await
        .expect("failed to start the Dex OIDC container");
    wait_for_dex_discovery(&dex_issuer).await;

    let started = flow::start_sign_in(&app, "oidc", &key, RETURN_PATH).await;
    let callback_url = complete_dex_password_login(&dex_issuer, &started.authorization_url).await;
    let callback = reqwest::Url::parse(&callback_url).expect("the callback URL parses");
    let req = crate::common::request::get()
        .uri(&callback[url::Position::BeforePath..])
        .insert_header(("Cookie", started.browser_cookie.clone()))
        .peer_addr(
            "127.0.0.1:12345"
                .parse()
                .expect("the test peer address parses"),
        )
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        flow::location(&resp),
        "http://localhost:8080/app/force-password-change?auth_redirect=login_success"
    );
    let (_, access) = flow::assert_signed_in_redirect(&resp);
    let set = flow::set_first_password(&app, &access, "dex-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let access = common::extract_cookie(&set, "ygg-access").expect("a new session");
    let links = flow::links(&app, &access).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["issuer"], dex_issuer);
    assert_eq!(links[0]["subject"], DEX_TEST_USER_SUBJECT);
    assert_eq!(links[0]["email_snapshot"], DEX_TEST_USER_EMAIL);
}
