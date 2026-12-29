//! Invitations on Forge's invitation flow (AsterForge #747): an administrator invites an address
//! (`POST /admin/users/invitations`), Forge mails the link (`/app/invite#token=…`) to it and
//! nowhere else, and the invitee accepts it once (`POST /auth/invitations/{token}/accept`),
//! which proves the address. Every refused link answers `auth.link_not_valid`.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::Method;
use serde_json::json;

use super::{PASSWORD, login, mailed_link, post, send};

const INVITE: &str = "/api/v1/admin/users/invitations";
const LINK: &str = "/app/invite#token=";

fn verify(token: &str) -> String {
    format!("/api/v1/auth/invitations/{token}")
}

fn accept(token: &str) -> String {
    format!("/api/v1/auth/invitations/{token}/accept")
}

#[actix_web::test]
async fn an_invitation_is_mailed_accepted_once_and_proves_the_address() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);

    let issued = post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "invitee@example.org" }),
    )
    .await;
    assert_eq!(issued.status, 201, "{}", issued.body);
    assert_eq!(issued.body["data"]["status"], "pending");
    assert_eq!(issued.body["data"]["email"], "invitee@example.org");
    assert!(
        issued.body["data"].get("invitation_url").is_none(),
        "the link goes by mail only"
    );
    let token = mailed_link(&state, &mailbox, "invitee@example.org", LINK).await;

    let shown = send(&app, Method::GET, &verify(&token), None).await;
    assert_eq!(shown.status, 200, "{}", shown.body);
    assert_eq!(shown.body["data"]["email"], "invitee@example.org");

    let accepted = post(
        &app,
        &accept(&token),
        None,
        json!({ "username": "invited_user", "password": PASSWORD }),
    )
    .await;
    assert_eq!(accepted.status, 201, "{}", accepted.body);
    assert_eq!(accepted.body["data"]["username"], "invited_user");
    assert_eq!(accepted.body["data"]["email"], "invitee@example.org");
    assert_eq!(
        accepted.body["data"]["email_standing"], "proven",
        "accepting proves the mailbox"
    );
    assert!(accepted.access.is_none(), "the invitee signs in next");
    let signed_in = login(&app, "invited_user", PASSWORD).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);

    let again = post(
        &app,
        &accept(&token),
        None,
        json!({ "username": "second_user", "password": PASSWORD }),
    )
    .await;
    assert_eq!(again.status, 400, "{}", again.body);
    assert_eq!(again.code(), "auth.link_not_valid");
    let shown_again = send(&app, Method::GET, &verify(&token), None).await;
    assert_eq!(shown_again.code(), "auth.link_not_valid");
    let second = login(&app, "second_user", PASSWORD).await;
    assert_eq!(
        second.code(),
        "auth.credentials_failed",
        "no second account"
    );
}

#[actix_web::test]
async fn a_superseded_or_revoked_invitation_link_is_not_valid() {
    let clock = aster_forge_utils::time::ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let (state, mailbox) = super::setup_site_on(&clock).await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);

    post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "twice@example.org" }),
    )
    .await;
    let first = mailed_link(&state, &mailbox, "twice@example.org", LINK).await;
    // An address gets one invitation mail a minute.
    clock.advance(chrono::TimeDelta::seconds(61));
    let reissued = post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "twice@example.org" }),
    )
    .await;
    assert_eq!(reissued.status, 201, "{}", reissued.body);
    let second = mailed_link(&state, &mailbox, "twice@example.org", LINK).await;
    assert_ne!(first, second, "a new invitation mails a new link");

    let superseded = post(
        &app,
        &accept(&first),
        None,
        json!({ "username": "first_try", "password": PASSWORD }),
    )
    .await;
    assert_eq!(superseded.status, 400, "{}", superseded.body);
    assert_eq!(superseded.code(), "auth.link_not_valid");

    let id = reissued.body["data"]["id"]
        .as_i64()
        .expect("an invitation id");
    let revoked = post(
        &app,
        &format!("{INVITE}/{id}/revoke"),
        Some(&admin),
        json!({}),
    )
    .await;
    assert_eq!(revoked.status, 200, "{}", revoked.body);
    assert_eq!(revoked.body["data"]["status"], "revoked");
    let again = post(
        &app,
        &format!("{INVITE}/{id}/revoke"),
        Some(&admin),
        json!({}),
    )
    .await;
    assert_eq!(again.status, 400, "{}", again.body);
    assert_eq!(again.code(), "user_invitation.not_pending");
    let missing = post(
        &app,
        &format!("{INVITE}/999999/revoke"),
        Some(&admin),
        json!({}),
    )
    .await;
    assert_eq!(missing.status, 404, "{}", missing.body);
    assert_eq!(missing.code(), "user_invitation.not_found");
    let dead = post(
        &app,
        &accept(&second),
        None,
        json!({ "username": "second_try", "password": PASSWORD }),
    )
    .await;
    assert_eq!(dead.status, 400, "{}", dead.body);
    assert_eq!(dead.code(), "auth.link_not_valid");
}

#[actix_web::test]
async fn unknown_links_are_not_valid() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    for token in ["not-a-token", &"a".repeat(64)] {
        let shown = send(&app, Method::GET, &verify(token), None).await;
        assert_eq!(shown.status, 400, "{}", shown.body);
        assert_eq!(shown.code(), "auth.link_not_valid");
        let accepted = post(
            &app,
            &accept(token),
            None,
            json!({ "username": "nobody_user", "password": PASSWORD }),
        )
        .await;
        assert_eq!(accepted.status, 400, "{}", accepted.body);
        assert_eq!(accepted.code(), "auth.link_not_valid");
    }
}

/// An invitation is mailed or not issued: without a public site URL or without mail delivery the
/// server answers 503 and keeps no invitation.
#[actix_web::test]
async fn inviting_needs_a_public_site_url_and_mail_delivery() {
    let (state, _mailbox) = crate::common::setup_with_mailbox().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);

    let no_site = post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "nowhere@example.org" }),
    )
    .await;
    assert_eq!(no_site.status, 503, "{}", no_site.body);
    assert_eq!(no_site.code(), "config.public_site_url_required");

    super::serve_site(&state);
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::mail::MAIL_SMTP_HOST.key(),
        "",
    );
    let no_mail = post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "nowhere@example.org" }),
    )
    .await;
    assert_eq!(no_mail.status, 503, "{}", no_mail.body);
    assert_eq!(no_mail.code(), "mail.not_configured");

    let listed = send(&app, Method::GET, INVITE, Some(&admin)).await;
    assert_eq!(listed.status, 200, "{}", listed.body);
    assert_eq!(listed.body["data"]["total"], 0, "no invitation kept");
}

#[actix_web::test]
async fn only_administrators_invite() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let user = register_user!(app, "plain_user", "plain@example.org", "password1234");

    let anonymous = post(&app, INVITE, None, json!({ "email": "x@example.org" })).await;
    assert_eq!(anonymous.status, 401, "{}", anonymous.body);
    let refused = post(
        &app,
        INVITE,
        Some(&user),
        json!({ "email": "x@example.org" }),
    )
    .await;
    assert_eq!(refused.status, 403, "{}", refused.body);
}

/// The captcha the invitation acceptance requires is checked before the link: a missing answer
/// leaves the invitation pending, and the same link accepts once the requirement is off.
#[actix_web::test]
async fn accepting_answers_the_captcha_first() {
    let (state, mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "captcha@example.org" }),
    )
    .await;
    let token = mailed_link(&state, &mailbox, "captcha@example.org", LINK).await;

    let refused = post(
        &app,
        &accept(&token),
        None,
        json!({ "username": "captcha_user", "password": PASSWORD }),
    )
    .await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(refused.code(), "auth.captcha_required");

    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED.key(),
        "false",
    );
    let accepted = post(
        &app,
        &accept(&token),
        None,
        json!({ "username": "captcha_user", "password": PASSWORD }),
    )
    .await;
    assert_eq!(accepted.status, 201, "{}", accepted.body);
}

/// The local address policy applies to the invited address on issue.
#[actix_web::test]
async fn the_local_address_policy_refuses_an_invitation() {
    let (state, _mailbox) = super::setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_LOCAL_EMAIL_ALLOWLIST.key(),
        r#"["allowed.test"]"#,
    );

    let refused = post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "blocked@example.com" }),
    )
    .await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(refused.code(), "auth.email_not_allowlisted");
    let allowed = post(
        &app,
        INVITE,
        Some(&admin),
        json!({ "email": "policy@allowed.test" }),
    )
    .await;
    assert_eq!(allowed.status, 201, "{}", allowed.body);
}
