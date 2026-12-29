//! Self-registration with activation on, and the activation link (`POST /auth/register/activate`).
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use serde_json::{Value, json};

use super::{PASSWORD, admin_view, login, mailed_link, post, register, send, set_config};

const ACTIVATE: &str = "/api/v1/auth/register/activate";
const LINK: &str = "/app/activate#token=";

#[actix_web::test]
async fn activation_takes_the_password_signs_in_and_proves_the_address() {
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
    assert_eq!(me.body["data"]["email_standing"], "proven");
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
    let (state, _mailbox) = super::setup_site().await;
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

/// A registration whose activation mail the stopped flow worker refuses still answers
/// "check your mail" (the registration itself committed), and the refusal lands in the audit
/// log as a mail delivery failure naming the account (review 2026-12-21 m13).
#[actix_web::test]
async fn a_registration_whose_activation_mail_is_refused_is_audited() {
    let (state, _mailbox) = crate::common::setup_without_flow_worker().await;
    super::serve_site(&state);
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;

    let answer = register(&app, "lost_mail_user", "lost@example.org").await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.body["data"]["requires_activation"], true);
    assert!(answer.access.is_none(), "no session before activation");

    let entries = crate::common::audit_entries(
        &state,
        aster_yggdrasil::services::ops::audit::AuditAction::MailDeliveryFailed,
    )
    .await;
    assert_eq!(entries.len(), 1, "the refused mail is audited once");
    // The account awaits activation, so the sign-in lookup does not see it; the admin view does.
    let account_id = super::admin_view(&app, &admin, "lost_mail_user")
        .await
        .and_then(|view| view["id"].as_i64())
        .expect("the registered account should show in the admin view");
    assert_eq!(entries[0].user_id, account_id);
    assert_eq!(entries[0].entity_type.as_str(), "mail");
    let details: Value = serde_json::from_str(
        entries[0]
            .details
            .as_deref()
            .expect("the refused-mail entry carries details"),
    )
    .expect("audit details should be JSON");
    assert_eq!(details["to_address"], "lost@example.org");
    assert_eq!(details["template_code"], "register_activation");
    assert_eq!(
        details["error"], "the deferred mail worker is not running",
        "the entry names the refusal"
    );
}

/// With activation on, a taken address answers like a free one: "check your mail", no session,
/// no account created. A taken name is still answered as such.
#[actix_web::test]
async fn registration_with_activation_hides_a_taken_address() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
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
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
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

/// An account stuck awaiting activation (its mail never arrives) is recovered by an administrator:
/// `PATCH /admin/users/{id}` with `activate: true` makes its address assumed, and it signs in.
/// Activating any other account changes nothing.
#[actix_web::test]
async fn an_administrator_activates_an_account_awaiting_activation() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;
    register(&app, "stuck_user", "stuck@example.org").await;
    let view = admin_view(&app, &admin, "stuck_user")
        .await
        .expect("account");
    assert_eq!(view["email_standing"], "awaiting_activation");
    let id = view["id"].as_i64().expect("id");
    let uri = format!("/api/v1/admin/users/{id}");

    let activated = super::call(
        &app,
        super::request(Method::PATCH, &uri, Some(&admin))
            .set_json(json!({ "activate": true }))
            .to_request(),
    )
    .await;
    assert_eq!(activated.status, 200, "{}", activated.body);
    assert_eq!(activated.body["data"]["email_standing"], "assumed");
    let signed_in = login(&app, "stuck_user", PASSWORD).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);

    let again = super::call(
        &app,
        super::request(Method::PATCH, &uri, Some(&admin))
            .set_json(json!({ "activate": true }))
            .to_request(),
    )
    .await;
    assert_eq!(again.status, 200, "nothing to do: {}", again.body);
    assert_eq!(again.body["data"]["email_standing"], "assumed");
}

/// Without a public site URL a mailed link has nowhere to point: a registration awaiting
/// activation and a reset request answer 500 `config.public_site_url_required`, and the
/// registration creates nothing (its name stays free).
#[actix_web::test]
async fn link_flows_without_a_public_site_url_answer_500_and_write_nothing() {
    let state = crate::common::setup().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    // Stored as before the settings page refused it (no public site URL).
    crate::common::apply_setting(&state, "auth_register_activation_enabled", "true");

    let refused = register(&app, "pending_user", "pending@example.org").await;
    assert_eq!(refused.status, 500, "{}", refused.body);
    assert_eq!(refused.code(), "config.public_site_url_required");
    assert!(refused.access.is_none());
    assert!(
        admin_view(&app, &admin, "pending_user").await.is_none(),
        "no account"
    );

    let reset = post(
        &app,
        "/api/v1/auth/password/reset/request",
        None,
        json!({ "email": "admin@example.com" }),
    )
    .await;
    assert_eq!(reset.status, 500, "{}", reset.body);
    assert_eq!(reset.code(), "config.public_site_url_required");

    // The name was never held: with the site configured, it registers.
    super::serve_site(&state);
    let registered = register(&app, "pending_user", "pending@example.org").await;
    assert_eq!(registered.status, 200, "{}", registered.body);
    assert_eq!(registered.body["data"]["requires_activation"], true);
}

#[actix_web::test]
async fn activation_resend_rejects_malformed_identifier_with_its_code() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;

    let refused = post(
        &app,
        "/api/v1/auth/register/resend",
        None,
        json!({ "identifier": "not an identifier!" }),
    )
    .await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(refused.code(), "auth.identifier_invalid");
}
