//! The external sign-in without mail delivery: a provider stored to create accounts after mail
//! confirmation creates them at the first sign-in when it vouches for the address; an address it
//! does not vouch for is refused with `mail.not_configured` instead of the mail step, and the
//! mail step refuses to queue mail.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::{body::MessageBody, dev::ServiceResponse, test};
use aster_forge_mail::MailTemplateCode;
use aster_yggdrasil::api::api_error_code::ApiErrorCode;
use aster_yggdrasil::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use aster_yggdrasil::runtime::AppState;
use serde_json::Value;

use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::mock::MockOidcProvider;
use crate::external_auth::oidc::{
    TestOidcProviderOptions, configure_oidc_public_site_url,
    create_external_auth_provider_with_key, start_login, start_mock_external_auth_provider,
};

const RETURN_PATH: &str = "/app/account/wardrobe";

/// Clears the `key` setting so mail delivery is no longer configured.
fn clear_mail_setting(state: &AppState, key: &str) {
    common::apply_setting(state, key, "");
    assert!(
        !state.runtime_config().mail_settings().is_configured(),
        "{key} cleared: mail delivery is unconfigured"
    );
}

/// A whole sign-in through the OIDC provider `key`: start, the provider's authorization, the
/// callback from the starting browser.
async fn sign_in<S, B, E>(app: &S, mock: &MockOidcProvider, key: &str) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let returning = start_login(app, mock, "oidc", key, RETURN_PATH).await;
    flow::finish_callback(app, &returning.state, Some(&returning.browser_cookie)).await
}

/// Asserts no mail-step mail is queued in the outbox: while mail delivery is not configured the
/// dispatcher claims nothing, so an empty inbox cannot tell a queued mail from none.
async fn assert_no_mail_step_queued(state: &AppState, case: &str) {
    common::flush_mail_outbox(state).await;
    let queued = state
        .mail_outbox_store()
        .find_latest(&[MailTemplateCode::new("external_auth_email_verification")])
        .await
        .expect("the outbox should read");
    assert!(
        queued.is_none(),
        "{case}: no mail-step mail was queued, found {queued:?}"
    );
}

/// The number of accounts the administrator's user listing counts.
async fn admin_user_total<S, B, E>(app: &S, admin: &str) -> u64
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::get()
        .uri("/api/v1/admin/users?limit=50")
        .insert_header(common::bearer_header(admin))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    body["data"]["total"]
        .as_u64()
        .expect("the user listing counts its accounts")
}

/// With either half of the SMTP settings missing, the provider's stored "after mail
/// confirmation" acts as immediate: a vouched address creates the account at the callback, with
/// no mail step and no mail.
#[actix_web::test]
async fn after_mail_confirmation_creates_at_the_callback_without_mail_delivery() {
    for missing in [MAIL_SMTP_HOST.key(), MAIL_FROM_ADDRESS.key()] {
        let (mock, server) = start_mock_external_auth_provider().await;
        let (state, mailbox) = common::setup_with_mailbox().await;
        configure_oidc_public_site_url(&state);
        clear_mail_setting(&state, missing);
        let app = create_test_app!(state.clone());
        let (admin, _) = register_and_login!(app);
        // The mock provider's default (`oidc-user@example.com`, `email_verified` true): the
        // provider vouches for the address, and is stored as `after_mail_confirmation`.
        let key = create_external_auth_provider_with_key(
            &app,
            &admin,
            TestOidcProviderOptions::mock(&mock.issuer),
        )
        .await;

        let resp = sign_in(&app, &mock, &key).await;
        let (location, access) = flow::assert_signed_in_redirect(&resp);
        assert!(
            location.contains("/app/force-password-change"),
            "{missing}: created accounts set a first password"
        );
        let me = flow::current_user(&app, &access).await;
        assert_eq!(me["email"], "oidc-user@example.com", "{missing}");
        assert_eq!(me["email_standing"], "assumed", "{missing}");
        assert_eq!(me["must_change_password"], true, "{missing}");
        assert_eq!(me["has_password"], false, "{missing}");
        assert_no_mail_step_queued(&state, missing).await;
        assert!(
            mailbox.messages().is_empty(),
            "{missing}: the mail step was never started"
        );
        server.stop(true).await;
    }
}

/// Without mail delivery, an address the provider does not vouch for (an unverified address, a
/// missing verification claim or no address at all) creates no account and refuses the callback
/// with `mail.not_configured`, never redirecting to the mail step.
#[actix_web::test]
async fn without_mail_delivery_an_unvouched_address_refuses_the_callback() {
    for (case, email, verified) in [
        ("unverified", Some("unverified@example.com"), Some(false)),
        ("missing verification", Some("oidc-user@example.com"), None),
        ("no address", None, Some(true)),
    ] {
        let (mock, server) = start_mock_external_auth_provider().await;
        match email {
            Some(email) => mock.set_email(email),
            None => mock.clear_email(),
        }
        match verified {
            Some(verified) => mock.set_email_verified(verified),
            None => mock.clear_email_verified_claim(),
        }
        let (state, mailbox) = common::setup_with_mailbox().await;
        configure_oidc_public_site_url(&state);
        clear_mail_setting(&state, MAIL_SMTP_HOST.key());
        let app = create_test_app!(state.clone());
        let (admin, _) = register_and_login!(app);
        let key = create_external_auth_provider_with_key(
            &app,
            &admin,
            TestOidcProviderOptions::mock(&mock.issuer),
        )
        .await;

        let resp = sign_in(&app, &mock, &key).await;
        assert_eq!(
            flow::assert_error_redirect(&resp).as_deref(),
            Some(ApiErrorCode::MailNotConfigured.as_str()),
            "{case}: the callback names the missing mail delivery"
        );
        assert_no_mail_step_queued(&state, case).await;
        assert!(mailbox.messages().is_empty(), "{case}: no mail was sent");
        assert_eq!(
            admin_user_total(&app, &admin).await,
            1,
            "{case}: no account was created"
        );
        server.stop(true).await;
    }
}

/// The mail step's start route refuses with `mail.not_configured` and queues no mail when mail
/// delivery is no longer configured after the sign-in reached the mail step.
#[actix_web::test]
async fn the_mail_step_refuses_to_send_without_mail_delivery() {
    let (mock, server) = start_mock_external_auth_provider().await;
    mock.set_email_verified(false);
    let (state, mailbox) = common::setup_with_mailbox().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(
        &app,
        &admin,
        TestOidcProviderOptions::mock(&mock.issuer),
    )
    .await;

    // Mail delivery is configured: the unvouched address reaches the mail step.
    let returning = start_login(&app, &mock, "oidc", &key, RETURN_PATH).await;
    let resp = flow::finish_callback(&app, &returning.state, Some(&returning.browser_cookie)).await;
    let pending = flow::mail_step_pending(&resp);
    clear_mail_setting(&state, MAIL_SMTP_HOST.key());

    let refused = flow::request_mail_step(
        &app,
        &returning.browser_cookie,
        &pending,
        "new-player@example.com",
    )
    .await;
    assert_eq!(refused.status(), 503);
    assert_eq!(
        flow::error_code(refused).await,
        ApiErrorCode::MailNotConfigured.as_str()
    );
    common::flush_mail_outbox(&state).await;
    assert!(
        mailbox.messages().is_empty(),
        "nothing was mailed or queued"
    );

    // Mail delivery configured again: the same pending sign-in can still send its link.
    common::apply_setting(&state, MAIL_SMTP_HOST.key(), "smtp.example.com");
    let sent = flow::request_mail_step(
        &app,
        &returning.browser_cookie,
        &pending,
        "new-player@example.com",
    )
    .await;
    assert_eq!(sent.status(), 200);
    assert!(
        flow::mailed_mail_step_link(&state, &mailbox)
            .await
            .is_some(),
        "the mail step's link is mailed once mail delivery is configured"
    );
    server.stop(true).await;
}
