//! Changing one's own address: request, resend, cancel and the confirmation, made in a signed-in
//! session of the account.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use serde_json::json;

use super::{PASSWORD, admin_view, login, mailed_link, post, register, send};

const CHANGE: &str = "/api/v1/auth/email/change";
const CONFIRM: &str = "/api/v1/auth/email/change/confirm";
const RESEND: &str = "/api/v1/auth/email/change/resend";
const LINK: &str = "/app/confirm-email#token=";

#[actix_web::test]
async fn email_change_is_confirmed_in_the_accounts_own_session() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let alex = register(&app, "alex_user", "alex@example.org")
        .await
        .access
        .expect("alex");
    let blake = register(&app, "blake_user", "blake@example.org")
        .await
        .access
        .expect("blake");

    let requested = post(
        &app,
        CHANGE,
        Some(&alex),
        json!({ "new_email": "Alex.New@Example.org" }),
    )
    .await;
    assert_eq!(requested.status, 200, "{}", requested.body);
    assert_eq!(requested.body["data"], "sent");
    let token = mailed_link(&state, &mailbox, "alex.new@example.org", LINK).await;
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(me.body["data"]["email_change_pending"], true, "{}", me.body);

    let anonymous = post(&app, CONFIRM, None, json!({ "token": token })).await;
    assert_eq!(anonymous.status, 401, "{}", anonymous.body);
    let other = post(&app, CONFIRM, Some(&blake), json!({ "token": token })).await;
    assert_eq!(
        other.status, 400,
        "another account's session: {}",
        other.body
    );
    assert_eq!(other.code(), "auth.link_not_valid");

    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(
        me.body["data"]["email"], "alex@example.org",
        "unchanged until confirmed"
    );

    let confirmed = post(&app, CONFIRM, Some(&alex), json!({ "token": token })).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    assert_eq!(confirmed.body["data"], "changed");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(me.body["data"]["email"], "alex.new@example.org");
    assert_eq!(me.body["data"]["email_standing"], "proven");
    assert_eq!(me.body["data"]["email_change_pending"], false);
    assert_eq!(
        login(&app, "alex.new@example.org", PASSWORD).await.status,
        200
    );

    let again = post(&app, CONFIRM, Some(&alex), json!({ "token": token })).await;
    assert_eq!(again.code(), "auth.link_not_valid", "spent: {}", again.body);
}

#[actix_web::test]
async fn email_change_cancel_kills_the_link_and_resend_needs_a_pending_change() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let alex = register(&app, "alex_user", "alex@example.org")
        .await
        .access
        .expect("alex");

    let nothing = post(&app, RESEND, Some(&alex), json!({})).await;
    assert_eq!(nothing.status, 404, "{}", nothing.body);
    assert_eq!(nothing.code(), "auth.email_change_not_pending");
    let idle_cancel = send(&app, Method::DELETE, CHANGE, Some(&alex)).await;
    assert_eq!(
        idle_cancel.status, 200,
        "cancel is idempotent: {}",
        idle_cancel.body
    );
    assert_eq!(idle_cancel.body["data"]["cancelled"], false);

    post(
        &app,
        CHANGE,
        Some(&alex),
        json!({ "new_email": "next@example.org" }),
    )
    .await;
    let token = mailed_link(&state, &mailbox, "next@example.org", LINK).await;
    let cancelled = send(&app, Method::DELETE, CHANGE, Some(&alex)).await;
    assert_eq!(cancelled.status, 200, "{}", cancelled.body);
    assert_eq!(cancelled.body["data"]["cancelled"], true);
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(me.body["data"]["email_change_pending"], false);
    let dead = post(&app, CONFIRM, Some(&alex), json!({ "token": token })).await;
    assert_eq!(
        dead.code(),
        "auth.link_not_valid",
        "cancelled: {}",
        dead.body
    );
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(me.body["data"]["email"], "alex@example.org");
}

#[actix_web::test]
async fn email_change_answers_same_address_and_hides_taken_ones() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let alex = register(&app, "alex_user", "alex@example.org")
        .await
        .access
        .expect("alex");
    register(&app, "blake_user", "blake@example.org").await;

    let taken = post(
        &app,
        CHANGE,
        Some(&alex),
        json!({ "new_email": "blake@example.org" }),
    )
    .await;
    assert_eq!(taken.status, 200, "{}", taken.body);
    assert_eq!(
        taken.body["data"], "sent",
        "a taken address answers like a free one"
    );

    let anonymous = post(&app, CHANGE, None, json!({ "new_email": "x@example.org" })).await;
    assert_eq!(anonymous.status, 401, "{}", anonymous.body);
}

/// MANIFEST §19 bug 1, third case: a registration may take an address another account has a
/// change pending to; that account's confirmation then answers "choose another".
#[actix_web::test]
async fn a_pending_change_loses_its_address_to_a_registration() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let carol = register(&app, "carolcrafts", "carol@example.org")
        .await
        .access
        .expect("carol");
    post(
        &app,
        CHANGE,
        Some(&carol),
        json!({ "new_email": "carol.new@example.org" }),
    )
    .await;
    let token = mailed_link(&state, &mailbox, "carol.new@example.org", LINK).await;

    let squatter = register(&app, "squatter", "carol.new@example.org").await;
    assert_eq!(squatter.status, 200, "{}", squatter.body);

    let confirmed = post(&app, CONFIRM, Some(&carol), json!({ "token": token })).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    assert_eq!(confirmed.body["data"], "choose_another");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&carol)).await;
    assert_eq!(me.body["data"]["email"], "carol@example.org");
}

/// The first administrator's address is assumed (setup mails nothing); asking for a change to it
/// mails a link to it, and confirming that link proves it.
#[actix_web::test]
async fn the_first_administrator_proves_its_assumed_address_with_a_link_to_it() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);

    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&admin)).await;
    assert_eq!(me.body["data"]["email_standing"], "assumed", "{}", me.body);
    assert_eq!(me.body["data"]["email_change_pending"], false);

    let requested = post(
        &app,
        CHANGE,
        Some(&admin),
        json!({ "new_email": "admin@example.com" }),
    )
    .await;
    assert_eq!(requested.status, 200, "{}", requested.body);
    assert_eq!(requested.body["data"], "sent");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&admin)).await;
    assert_eq!(me.body["data"]["email_change_pending"], true);
    let token = mailed_link(&state, &mailbox, "admin@example.com", LINK).await;
    let mails_to_admin = || {
        mailbox
            .messages()
            .iter()
            .filter(|message| message.to.address == "admin@example.com")
            .count()
    };
    let before = mails_to_admin();

    let confirmed = post(&app, CONFIRM, Some(&admin), json!({ "token": token })).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    assert_eq!(confirmed.body["data"], "proven", "{}", confirmed.body);
    crate::common::flush_mail_outbox(&state).await;
    assert_eq!(
        mails_to_admin(),
        before,
        "proving the own address mails no change notice"
    );
    state
        .audit_writer()
        .flush(tokio::time::Instant::now() + std::time::Duration::from_secs(5))
        .await
        .expect("audit writer flush");
    let audit = send(
        &app,
        Method::GET,
        "/api/v1/admin/audit-logs?action=user_email_proven&limit=1",
        Some(&admin),
    )
    .await;
    assert_eq!(audit.status, 200, "{}", audit.body);
    assert_eq!(audit.body["data"]["total"], 1, "{}", audit.body);
    let details: serde_json::Value = serde_json::from_str(
        audit.body["data"]["items"][0]["details"]
            .as_str()
            .expect("audit details"),
    )
    .expect("audit details json");
    assert_eq!(details["event"], "proven_by_email_change");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&admin)).await;
    assert_eq!(me.body["data"]["email"], "admin@example.com");
    assert_eq!(me.body["data"]["email_standing"], "proven");
    assert_eq!(me.body["data"]["email_change_pending"], false);

    let again = post(
        &app,
        CHANGE,
        Some(&admin),
        json!({ "new_email": "admin@example.com" }),
    )
    .await;
    assert_eq!(
        again.body["data"], "same_address",
        "proven now: {}",
        again.body
    );
}

/// A pending change does not follow the address an administrator moves (#138): the update
/// writes the administrator's address, ends the account's sessions (an address is an identity)
/// and drops the pending change with its link. Back in a fresh session, the mailed link
/// confirms nothing (`auth.link_not_valid`), nothing is pending any more, and a resend answers
/// "nothing pending" (404) and mails no fresh link. The control of these refusals is
/// [`an_untouched_pending_change_confirms_as_before`] below.
#[actix_web::test]
async fn an_administrators_address_move_drops_a_pending_change_and_kills_its_link() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    let alex = register(&app, "alex_user", "alex@example.org")
        .await
        .access
        .expect("alex");

    let requested = post(
        &app,
        CHANGE,
        Some(&alex),
        json!({ "new_email": "alex.new@example.org" }),
    )
    .await;
    assert_eq!(requested.status, 200, "{}", requested.body);
    let token = mailed_link(&state, &mailbox, "alex.new@example.org", LINK).await;

    // The administrator's update writes another confirmed address and ends the account's
    // sessions.
    let view = admin_view(&app, &admin, "alex_user")
        .await
        .expect("account");
    let id = view["id"].as_i64().expect("id");
    let uri = format!("/api/v1/admin/users/{id}");
    let moved = super::call(
        &app,
        super::request(Method::PATCH, &uri, Some(&admin))
            .set_json(json!({ "email": "alex.moved@example.org" }))
            .to_request(),
    )
    .await;
    assert_eq!(moved.status, 200, "{}", moved.body);
    assert_eq!(moved.body["data"]["email"], "alex.moved@example.org");
    let ended = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(
        ended.status, 401,
        "the move ends the sessions: {}",
        ended.body
    );

    // Back in a fresh session, the link confirms nothing and nothing is pending any more: the
    // account keeps the administrator's address, and the change was dropped with it.
    let alex = login(&app, "alex_user", PASSWORD)
        .await
        .access
        .expect("alex again");
    let refused = post(&app, CONFIRM, Some(&alex), json!({ "token": token })).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(refused.code(), "auth.link_not_valid");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(
        me.body["data"]["email"], "alex.moved@example.org",
        "{}",
        me.body
    );
    assert_eq!(
        me.body["data"]["email_change_pending"], false,
        "the move dropped the change: {}",
        me.body
    );

    // A resend answers "nothing pending" and mails no fresh link for the old new address.
    let links_to_c = || {
        mailbox
            .messages()
            .iter()
            .filter(|message| message.to.address == "alex.new@example.org")
            .count()
    };
    let before = links_to_c();
    let resent = post(&app, RESEND, Some(&alex), json!({})).await;
    assert_eq!(resent.status, 404, "{}", resent.body);
    assert_eq!(resent.code(), "auth.email_change_not_pending");
    crate::common::flush_mail_outbox(&state).await;
    assert_eq!(links_to_c(), before, "a dropped change mails no fresh link");
}

/// The control of the two refusals above (#138): with the confirmed address untouched between
/// the request and the confirmation, A to C confirms as before.
#[actix_web::test]
async fn an_untouched_pending_change_confirms_as_before() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let alex = register(&app, "alex_user", "alex@example.org")
        .await
        .access
        .expect("alex");

    post(
        &app,
        CHANGE,
        Some(&alex),
        json!({ "new_email": "alex.new@example.org" }),
    )
    .await;
    let token = mailed_link(&state, &mailbox, "alex.new@example.org", LINK).await;
    let confirmed = post(&app, CONFIRM, Some(&alex), json!({ "token": token })).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    assert_eq!(confirmed.body["data"], "changed");
    let me = send(&app, Method::GET, "/api/v1/auth/me", Some(&alex)).await;
    assert_eq!(me.body["data"]["email"], "alex.new@example.org");
    assert_eq!(me.body["data"]["email_change_pending"], false);
}
