//! Self-registration with activation on, and the activation link (`POST /auth/register/activate`).

use actix_web::http::Method;
use serde_json::json;

use super::{PASSWORD, admin_view, login, mailed_link, post, register, send, set_config};

const ACTIVATE: &str = "/api/v1/auth/register/activate";
const LINK: &str = "/app/activate?token=";

#[actix_web::test]
async fn activation_takes_the_password_signs_in_and_proves_the_address() {
    let (state, mailbox) = crate::common::setup_with_mailbox().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!(true),
    )
    .await;

    let answer = register(&app, "pending_user", "pending@example.org").await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.body["data"]["requires_activation"], true);
    assert!(answer.access.is_none(), "no session before activation");
    let view = admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(view["email_standing"], "awaiting_activation");
    let refused = login(&app, "pending_user", PASSWORD).await;
    assert_eq!(
        refused.code(),
        "auth.credentials_failed",
        "{}",
        refused.body
    );

    let token = mailed_link(&state, &mailbox, "pending@example.org", LINK).await;
    let wrong = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": token, "password": "not-the-password" }),
    )
    .await;
    assert_eq!(wrong.status, 401, "a wrong password: {}", wrong.body);
    let view = admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(
        view["email_standing"], "awaiting_activation",
        "nothing changed"
    );

    let activated = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": token, "password": PASSWORD }),
    )
    .await;
    assert_eq!(activated.status, 200, "{}", activated.body);
    assert_eq!(activated.body["data"]["status"], "authenticated");
    let access = activated.access.expect("the activation signs in");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&access)).await;
    assert_eq!(me.body["data"]["username"], "pending_user");
    assert_eq!(me.body["data"]["email_verified"], true);
    let view = admin_view(&app, &admin, "pending_user")
        .await
        .expect("account");
    assert_eq!(view["email_standing"], "proven");

    let again = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": token, "password": PASSWORD }),
    )
    .await;
    assert_eq!(again.status, 400, "a spent link: {}", again.body);
    assert_eq!(again.code(), "auth.link_not_valid");
}

#[actix_web::test]
async fn activation_refuses_unknown_and_blank_links() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state);

    let unknown = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": "never-issued", "password": PASSWORD }),
    )
    .await;
    assert_eq!(unknown.status, 400, "{}", unknown.body);
    assert_eq!(unknown.code(), "auth.link_not_valid");

    let blank = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": " ", "password": PASSWORD }),
    )
    .await;
    assert_eq!(blank.status, 400, "{}", blank.body);
    assert_ne!(
        blank.code(),
        "auth.link_not_valid",
        "validated before Forge"
    );
}

/// With activation on, a taken address answers like a free one: "check your mail", no session,
/// no account created. A taken name is still answered as such.
#[actix_web::test]
async fn registration_with_activation_hides_a_taken_address() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!(true),
    )
    .await;

    let free = register(&app, "first_user", "first@example.org").await;
    let taken = register(&app, "second_user", "FIRST@example.org").await;
    assert_eq!(taken.status, free.status, "{}", taken.body);
    assert_eq!(taken.body["data"], free.body["data"], "the same answer");
    assert!(taken.access.is_none());
    assert!(
        admin_view(&app, &admin, "second_user").await.is_none(),
        "no account for a taken address"
    );
    // The administrator's own address is taken too.
    let admins = register(&app, "third_user", "admin@example.com").await;
    assert_eq!(admins.body["data"], free.body["data"]);

    let name = register(&app, "FIRST_USER", "other@example.org").await;
    assert_eq!(name.status, 400, "{}", name.body);
    assert_eq!(name.code(), "auth.username_exists");
}

/// Resending an activation answers alike for every identifier.
#[actix_web::test]
async fn activation_resend_answers_alike_for_every_identifier() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!(true),
    )
    .await;
    register(&app, "resend_user", "resend@example.org").await;

    let unknown = post(
        &app,
        "/api/v1/auth/register/resend",
        None,
        json!({ "identifier": "nobody@example.org" }),
    )
    .await;
    let known = post(
        &app,
        "/api/v1/auth/register/resend",
        None,
        json!({ "identifier": "resend@example.org" }),
    )
    .await;
    assert_eq!(unknown.status, 200, "{}", unknown.body);
    assert_eq!(known.status, unknown.status);
    assert_eq!(known.body, unknown.body, "the same answer");
}
