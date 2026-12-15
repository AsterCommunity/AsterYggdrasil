//! The session-less steps that sign an account in (setup, a registration that needs no
//! activation, the instance's first registration) check the request's source like a sign-in
//! form: a request that names no source, or another site, is refused before anything is written.
//! A registration awaiting activation issues no session and is not checked.

use actix_web::http::Method;
use serde_json::{Value, json};

use super::{PASSWORD, login, post, post_from, register, send, set_config};
use crate::common::BROWSER_ORIGIN;

const OTHER_SITE: &str = "https://other.example.net";

fn account(username: &str, email: &str) -> Value {
    json!({ "username": username, "email": email, "password": PASSWORD })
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
async fn setup_from_another_site_or_no_site_is_refused_and_writes_nothing() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state.clone());
    let mut body = account("admin", "admin@example.com");
    body["public_site_url"] = json!(OTHER_SITE);

    let foreign = post_from(&app, "/api/v1/auth/setup", OTHER_SITE, body.clone()).await;
    let unnamed = post(&app, "/api/v1/auth/setup", None, body).await;
    for refused in [foreign, unnamed] {
        assert_eq!(refused.status, 403, "{}", refused.body);
        assert_eq!(refused.code(), "forbidden", "{}", refused.body);
        assert!(refused.access.is_none(), "no session");
    }
    assert!(!initialized(&app).await, "no account");

    let admin = post_from(
        &app,
        "/api/v1/auth/setup",
        BROWSER_ORIGIN,
        account("admin", "admin@example.com"),
    )
    .await;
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
async fn a_registration_that_signs_in_must_come_from_the_site() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);

    let foreign = post_from(
        &app,
        "/api/v1/auth/register",
        OTHER_SITE,
        account("foreign_user", "foreign@example.org"),
    )
    .await;
    let unnamed = post(
        &app,
        "/api/v1/auth/register",
        None,
        account("foreign_user", "foreign@example.org"),
    )
    .await;
    for refused in [foreign, unnamed] {
        assert_eq!(refused.status, 403, "{}", refused.body);
        assert_eq!(refused.code(), "forbidden", "{}", refused.body);
        assert!(refused.access.is_none(), "no session");
    }
    assert!(
        super::admin_view(&app, &admin, "foreign_user").await.is_none(),
        "no account"
    );
    let never = login(&app, "foreign_user", PASSWORD).await;
    assert_eq!(never.code(), "auth.credentials_failed", "{}", never.body);

    let registered = register(&app, "site_user", "site@example.org").await;
    assert_eq!(registered.status, 200, "{}", registered.body);
    assert!(registered.access.is_some(), "a registration from the site signs in");
}

#[actix_web::test]
async fn the_first_registration_must_come_from_the_site_even_with_activation_on() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state.clone());
    // The instance's first account becomes its administrator and signs in at once, activation
    // or not.
    state
        .runtime_config
        .values()
        .apply(crate::common::system_config_model(
            "auth_register_activation_enabled",
            "true",
        ));

    let refused = post_from(
        &app,
        "/api/v1/auth/register",
        OTHER_SITE,
        account("first_user", "first@example.org"),
    )
    .await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert!(refused.access.is_none(), "no session");
    assert!(!initialized(&app).await, "no account");

    let first = register(&app, "first_user", "first@example.org").await;
    assert_eq!(first.status, 200, "{}", first.body);
    assert!(first.access.is_some(), "the first account signs in");
}

#[actix_web::test]
async fn a_registration_awaiting_activation_signs_in_only_from_its_link() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;

    // No session comes of it, so its source is not checked.
    let pending = post_from(
        &app,
        "/api/v1/auth/register",
        OTHER_SITE,
        account("pending_user", "pending@example.org"),
    )
    .await;
    assert_eq!(pending.status, 200, "{}", pending.body);
    assert_eq!(pending.body["data"]["requires_activation"], true);
    assert!(pending.access.is_none(), "no session before activation");
    let view = super::admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(view["email_standing"], "awaiting_activation");
}
