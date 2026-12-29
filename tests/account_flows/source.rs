//! The session-less steps that issue a session (setup, a registration that signs in, the
//! activation link, the reset link) check the request's source as the sign-in does: a request
//! naming another site (`Origin`, `Referer` or `Sec-Fetch-Site: cross-site`) is refused before
//! anything is written or a link is spent; one naming no source passes. A registration awaiting
//! activation issues no session and is not checked.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use serde_json::{Value, json};

use super::{
    Answer, PASSWORD, admin_view, call, login, mailed_link, post, post_from, register, request,
    send, set_config,
};

const OTHER_SITE: &str = "https://other.example.net";
const SETUP: &str = "/api/v1/auth/setup";
const REGISTER: &str = "/api/v1/auth/register";
const ACTIVATE: &str = "/api/v1/auth/register/activate";
const ACTIVATION_LINK: &str = "/app/activate#token=";
const RESET_REQUEST: &str = "/api/v1/auth/password/reset/request";
const RESET_CONFIRM: &str = "/api/v1/auth/password/reset/confirm";
const RESET_LINK: &str = "/app/reset-password#token=";
const NEW_PASSWORD: &str = "new-password-5678";

fn account(username: &str, email: &str) -> Value {
    json!({ "username": username, "email": email, "password": PASSWORD })
}

/// `POST uri` from another site: once naming it in `Origin`, once as a cross-site fetch.
async fn from_other_sites<S, B>(app: &S, uri: &str, body: &Value) -> [Answer; 2]
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let named = post_from(app, uri, OTHER_SITE, body.clone()).await;
    let fetched = call(
        app,
        request(Method::POST, uri, None)
            .insert_header(("Sec-Fetch-Site", "cross-site"))
            .set_json(body)
            .to_request(),
    )
    .await;
    [named, fetched]
}

fn assert_refused(refused: &Answer) {
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert_eq!(
        refused.code(),
        "auth.request_source_untrusted",
        "{}",
        refused.body
    );
    assert!(refused.access.is_none(), "no session");
}

/// Whether the instance has had an account, as the frontend asks.
async fn initialized<S, B>(app: &S) -> bool
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let check = send(app, Method::GET, "/api/v1/auth/check", None).await;
    assert_eq!(check.status, 200, "{}", check.body);
    check.body["data"]["initialized"]
        .as_bool()
        .expect("initialized flag")
}

#[actix_web::test]
async fn setup_from_another_site_is_refused_and_writes_nothing() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let mut body = account("admin", "admin@example.com");
    body["public_site_url"] = json!(OTHER_SITE);

    for refused in from_other_sites(&app, SETUP, &body).await {
        assert_refused(&refused);
    }
    assert!(!initialized(&app).await, "no account");

    // Not refused only because the instance is still empty: the site URL was never saved.
    let admin = post(&app, SETUP, None, account("admin", "admin@example.com")).await;
    assert_eq!(admin.status, 200, "{}", admin.body);
    let admin = admin.access.expect("the setup signs in");
    let site = send(
        &app,
        Method::GET,
        "/api/v1/admin/config/public_site_url",
        Some(&admin),
    )
    .await;
    assert_eq!(site.status, 200, "{}", site.body);
    assert!(
        !site.body["data"].to_string().contains(OTHER_SITE),
        "the refused setup saved no site URL: {}",
        site.body
    );
}

#[actix_web::test]
async fn setup_naming_no_source_signs_in() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());

    let admin = post(&app, SETUP, None, account("admin", "admin@example.com")).await;
    assert_eq!(admin.status, 200, "{}", admin.body);
    assert!(admin.access.is_some(), "the setup signs in");
    assert!(initialized(&app).await);
}

#[actix_web::test]
async fn a_registration_that_signs_in_from_another_site_is_refused_and_writes_nothing() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);

    let body = account("foreign_user", "foreign@example.org");
    for refused in from_other_sites(&app, REGISTER, &body).await {
        assert_refused(&refused);
    }
    assert!(
        admin_view(&app, &admin, "foreign_user").await.is_none(),
        "no account"
    );
    let never = login(&app, "foreign_user", PASSWORD).await;
    assert_eq!(never.code(), "auth.credentials_failed", "{}", never.body);
}

#[actix_web::test]
async fn a_registration_naming_no_source_signs_in() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);

    let registered = post(
        &app,
        REGISTER,
        None,
        account("plain_user", "plain@example.org"),
    )
    .await;
    assert_eq!(registered.status, 200, "{}", registered.body);
    assert!(registered.access.is_some(), "the registration signs in");
}

#[actix_web::test]
async fn the_first_registration_is_checked_even_with_activation_on() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    // The instance's first account becomes its administrator and signs in at once, activation
    // or not: it is setup by another door.
    crate::common::apply_setting(&state, "auth_register_activation_enabled", "true");

    let body = account("first_user", "first@example.org");
    for refused in from_other_sites(&app, REGISTER, &body).await {
        assert_refused(&refused);
    }
    assert!(!initialized(&app).await, "no account");

    let first = post(&app, REGISTER, None, body).await;
    assert_eq!(first.status, 200, "{}", first.body);
    assert!(first.access.is_some(), "the first account signs in");
}

#[actix_web::test]
async fn a_registration_awaiting_activation_is_not_checked() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;

    let pending = post_from(
        &app,
        REGISTER,
        OTHER_SITE,
        account("pending_user", "pending@example.org"),
    )
    .await;
    assert_eq!(pending.status, 200, "{}", pending.body);
    assert_eq!(pending.body["data"]["requires_activation"], true);
    assert!(pending.access.is_none(), "no session before activation");
    let view = admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(view["email_standing"], "awaiting_activation");
}

#[actix_web::test]
async fn an_activation_from_another_site_is_refused_and_keeps_its_link() {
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
    register(&app, "pending_user", "pending@example.org").await;
    let token = mailed_link(&state, &mailbox, "pending@example.org", ACTIVATION_LINK).await;

    let body = json!({ "token": token, "password": PASSWORD });
    for refused in from_other_sites(&app, ACTIVATE, &body).await {
        assert_refused(&refused);
    }
    let view = admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(
        view["email_standing"], "awaiting_activation",
        "not activated"
    );

    // The link was not spent: the same link, naming no source, activates and signs in.
    let activated = post(&app, ACTIVATE, None, body).await;
    assert_eq!(activated.status, 200, "{}", activated.body);
    assert!(activated.access.is_some(), "the activation signs in");
    let view = admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(view["email_standing"], "proven");
}

#[actix_web::test]
async fn a_reset_from_another_site_is_refused_and_keeps_the_password_and_its_link() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    register(&app, "reset_user", "reset@example.org").await;
    post(
        &app,
        RESET_REQUEST,
        None,
        json!({ "email": "reset@example.org" }),
    )
    .await;
    let token = mailed_link(&state, &mailbox, "reset@example.org", RESET_LINK).await;

    let body = json!({ "token": token, "new_password": NEW_PASSWORD });
    for refused in from_other_sites(&app, RESET_CONFIRM, &body).await {
        assert_refused(&refused);
    }
    let old = login(&app, "reset_user", PASSWORD).await;
    assert_eq!(old.status, 200, "the password is unchanged: {}", old.body);

    // The link was not spent: the same link, naming no source, resets and signs in.
    let reset = post(&app, RESET_CONFIRM, None, body).await;
    assert_eq!(reset.status, 200, "{}", reset.body);
    assert!(reset.access.is_some(), "the review session's cookies");
    let new = login(&app, "reset_user", NEW_PASSWORD).await;
    assert_eq!(new.code(), "auth.access_review_pending", "{}", new.body);
    assert_eq!(
        login(&app, "reset_user", PASSWORD).await.code(),
        "auth.credentials_failed"
    );
}
