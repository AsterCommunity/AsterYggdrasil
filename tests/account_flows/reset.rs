//! The password reset by a mailed link: request, preview and confirmation.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use serde_json::json;

use super::{PASSWORD, login, mailed_link, post, register, send, set_config};

const REQUEST: &str = "/api/v1/auth/password/reset/request";
const CONFIRM: &str = "/api/v1/auth/password/reset/confirm";
const LINK: &str = "/app/reset-password#token=";
const NEW_PASSWORD: &str = "new-password-5678";

fn preview_uri(token: &str) -> String {
    format!(
        "/api/v1/auth/password/reset/preview?token={}",
        urlencoding::encode(token)
    )
}

#[actix_web::test]
async fn reset_request_answers_alike_for_every_address() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    setup_admin!(app);
    register(&app, "reset_user", "reset@example.org").await;

    let known = post(&app, REQUEST, None, json!({ "email": "reset@example.org" })).await;
    let unknown = post(
        &app,
        REQUEST,
        None,
        json!({ "email": "nobody@example.org" }),
    )
    .await;
    assert_eq!(known.status, 200, "{}", known.body);
    assert_eq!(known.body, unknown.body, "the same answer");
}

/// An address nobody proved (activation off): the preview warns that the reset also removes the
/// account's other ways in; the confirmation sets the password and signs in restricted to the
/// access review, which no other sign-in can take over; the old password stops working; the link
/// is spent.
#[actix_web::test]
async fn reset_of_an_unproven_address_warns_sets_the_password_and_spends_the_link() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    register(&app, "reset_user", "reset@example.org").await;
    post(&app, REQUEST, None, json!({ "email": "reset@example.org" })).await;
    let token = mailed_link(&state, &mailbox, "reset@example.org", LINK).await;

    let preview = send(&app, Method::GET, &preview_uri(&token), None).await;
    assert_eq!(preview.status, 200, "{}", preview.body);
    assert_eq!(preview.body["data"], "removes_credentials");

    let short = post(
        &app,
        CONFIRM,
        None,
        json!({ "token": token, "new_password": "short" }),
    )
    .await;
    assert_eq!(short.status, 400, "{}", short.body);
    // The password policy refuses it, and the link stays usable.
    assert_eq!(short.code(), "auth.password_policy_failed");

    let done = post(
        &app,
        CONFIRM,
        None,
        json!({ "token": token, "new_password": NEW_PASSWORD }),
    )
    .await;
    assert_eq!(done.status, 200, "{}", done.body);
    assert_eq!(
        done.body["data"]["session"]["status"], "access_review_required",
        "{}",
        done.body
    );
    assert!(done.access.is_some(), "the review session's cookies");

    assert_eq!(
        login(&app, "reset_user", PASSWORD).await.code(),
        "auth.credentials_failed"
    );
    // The new password works, but only the reset's session finishes the review.
    let elsewhere = login(&app, "reset_user", NEW_PASSWORD).await;
    assert_eq!(elsewhere.status, 409, "{}", elsewhere.body);
    assert_eq!(elsewhere.code(), "auth.access_review_pending");

    let again = post(
        &app,
        CONFIRM,
        None,
        json!({ "token": token, "new_password": "third-password-9" }),
    )
    .await;
    assert_eq!(again.status, 400, "{}", again.body);
    assert_eq!(again.code(), "auth.link_not_valid");
    let spent = send(&app, Method::GET, &preview_uri(&token), None).await;
    assert_eq!(spent.body["data"], "link_not_valid");
}

/// A proven address (activated by its link) keeps its other ways in.
#[actix_web::test]
async fn reset_of_a_proven_address_keeps_credentials() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;
    register(&app, "proven_user", "proven@example.org").await;
    let activation = mailed_link(
        &state,
        &mailbox,
        "proven@example.org",
        "/app/activate#token=",
    )
    .await;
    let activated = post(
        &app,
        "/api/v1/auth/register/activate",
        None,
        json!({ "token": activation, "password": PASSWORD }),
    )
    .await;
    assert_eq!(activated.status, 200, "{}", activated.body);

    post(
        &app,
        REQUEST,
        None,
        json!({ "email": "proven@example.org" }),
    )
    .await;
    let token = mailed_link(&state, &mailbox, "proven@example.org", LINK).await;
    let preview = send(&app, Method::GET, &preview_uri(&token), None).await;
    assert_eq!(
        preview.body["data"], "keeps_credentials",
        "{}",
        preview.body
    );
}

#[actix_web::test]
async fn reset_preview_and_confirmation_refuse_unknown_links() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);

    let preview = send(&app, Method::GET, &preview_uri("never-issued"), None).await;
    assert_eq!(preview.status, 200, "{}", preview.body);
    assert_eq!(preview.body["data"], "link_not_valid");

    let confirm = post(
        &app,
        CONFIRM,
        None,
        json!({ "token": "never-issued", "new_password": NEW_PASSWORD }),
    )
    .await;
    assert_eq!(confirm.status, 400, "{}", confirm.body);
    assert_eq!(confirm.code(), "auth.link_not_valid");
}
