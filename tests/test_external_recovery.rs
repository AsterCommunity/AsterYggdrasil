//! Integration tests: external-auth recovery is bound to the browser that started it, and a
//! verified address of an existing account links only when that account signs in.

#[macro_use]
mod common;

mod external_auth;

use actix_web::test;
use aster_forge_utils::time::{Clock, SystemClock};
use aster_yggdrasil::db::repository::external_auth_identity_repo;
use aster_yggdrasil::entities::{
    auth_session, external_auth_email_verification_flow, external_auth_identity, user,
};
use external_auth::oidc::*;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter,
};
use serde_json::Value;

const INVALID_REDIRECT: &str =
    "http://localhost:8080/app/login?external_auth=email_verification_invalid";

/// Mock provider without an email claim, a site with an admin, one existing account
/// `owner` / `owner@example.com` / `password123`, and an OIDC provider without automatic
/// linking or provisioning.
macro_rules! recovery_site {
    ($subject:expr) => {{
        let (mock_provider, server) = start_mock_external_auth_provider().await;
        mock_provider.set_subject($subject);
        mock_provider.clear_email();
        let state = common::setup().await;
        configure_oidc_public_site_url(&state);
        let app = create_test_app!(state.clone());
        let (admin_token, _) = register_and_login!(app);
        let owner_id = admin_create_user!(
            app,
            admin_token,
            "owner",
            "owner@example.com",
            "password123"
        );
        let provider_key = create_external_auth_provider_with_key(
            &app,
            &admin_token,
            TestOidcProviderOptions::mock(&mock_provider.issuer),
        )
        .await;
        (
            mock_provider,
            server,
            state,
            app,
            admin_token,
            owner_id,
            provider_key,
        )
    }};
}

async fn identities(
    state: &aster_yggdrasil::runtime::AppState,
) -> Vec<external_auth_identity::Model> {
    external_auth_identity::Entity::find()
        .all(state.writer_db())
        .await
        .expect("identities should query")
}

async fn only_flow(
    state: &aster_yggdrasil::runtime::AppState,
) -> external_auth_email_verification_flow::Model {
    let mut flows = external_auth_email_verification_flow::Entity::find()
        .all(state.writer_db())
        .await
        .expect("flows should query");
    assert_eq!(flows.len(), 1);
    flows.remove(0)
}

async fn sessions_of(state: &aster_yggdrasil::runtime::AppState, user_id: i64) -> u64 {
    auth_session::Entity::find()
        .filter(auth_session::Column::UserId.eq(user_id))
        .count(state.writer_db())
        .await
        .expect("sessions should count")
}

async fn sent_mail_count(state: &aster_yggdrasil::runtime::AppState) -> usize {
    common::flush_mail_outbox(state).await;
    aster_forge_mail::memory_sender_ref(&state.mail_sender)
        .expect("memory mail sender should be available in tests")
        .messages()
        .len()
}

fn location<B>(resp: &actix_web::dev::ServiceResponse<B>) -> &str {
    resp.headers()
        .get("Location")
        .and_then(|value| value.to_str().ok())
        .expect("redirect should carry a location")
}

#[actix_web::test]
async fn confirm_from_another_browser_fails_and_creates_no_identity() {
    let (mock_provider, server, state, app, _admin, _owner, provider_key) =
        recovery_site!("second-browser-subject");
    let users_before = user::Entity::find()
        .count(state.writer_db())
        .await
        .expect("users should count");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/files").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "newcomer@example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;

    // The mailbox owner opens the link in a browser that never started the flow.
    for other in [None, Some(browser.without_cookie())] {
        let resp = confirm_oidc_email_verification(&app, &token, other.as_ref()).await;
        assert_eq!(resp.status(), 302);
        assert_eq!(location(&resp), INVALID_REDIRECT);
        assert!(common::extract_cookie(&resp, "aster_access").is_none());
    }
    // A cookie of another flow is not a proof for this one, and a guessed value under this
    // flow's cookie name is not either.
    let foreign = RecoveryBrowser {
        cookie_name: format!("{RECOVERY_COOKIE_PREFIX}{}", "0".repeat(64)),
        ..browser.clone()
    };
    let forged = RecoveryBrowser {
        cookie_value: "forged-proof".to_string(),
        ..browser.clone()
    };
    for other in [&foreign, &forged] {
        let resp = confirm_oidc_email_verification(&app, &token, Some(other)).await;
        assert_eq!(location(&resp), INVALID_REDIRECT);
    }
    let resp = link_oidc_with_password(&app, &forged, "owner", "password123").await;
    assert_eq!(resp.status(), 400);

    assert!(identities(&state).await.is_empty());
    assert_eq!(
        user::Entity::find()
            .count(state.writer_db())
            .await
            .expect("users should count"),
        users_before
    );
    assert!(only_flow(&state).await.consumed_at.is_none());

    // The refused attempts consumed nothing: the initiating browser still finishes.
    let resp = confirm_oidc_email_verification(&app, &token, Some(&browser)).await;
    assert_eq!(resp.status(), 302);
    assert!(common::extract_cookie(&resp, "aster_access").is_some());
    assert_eq!(cleared_recovery_cookies(&resp), vec![browser.cookie_name]);
    assert_eq!(identities(&state).await.len(), 1);

    server.stop(true).await;
}

#[actix_web::test]
async fn confirm_for_existing_account_links_only_after_password_sign_in() {
    let (mock_provider, server, state, app, _admin, owner_id, provider_key) =
        recovery_site!("existing-account-subject");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/files").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "Owner@Example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;
    let sessions_before = sessions_of(&state, owner_id).await;

    let resp = confirm_oidc_email_verification(&app, &token, Some(&browser)).await;
    let pending = oidc_link_pending_flow(&resp);
    assert_ne!(pending.flow_token, browser.flow_token);
    assert_eq!(pending.cookie_value, browser.cookie_value);
    assert_eq!(
        cleared_recovery_cookies(&resp),
        vec![browser.cookie_name.clone()]
    );
    assert!(identities(&state).await.is_empty(), "confirm must not link");
    assert_eq!(sessions_of(&state, owner_id).await, sessions_before);
    let flow = only_flow(&state).await;
    assert!(flow.consumed_at.is_none());
    assert_eq!(flow.target_email.as_deref(), Some("owner@example.com"));

    // The token the confirm replaced is spent.
    let resp = link_oidc_with_password(&app, &browser, "owner", "password123").await;
    assert_eq!(resp.status(), 400);
    // A wrong password links nothing and keeps the link pending.
    let resp = link_oidc_with_password(&app, &pending, "owner", "wrong-password").await;
    assert_eq!(resp.status(), 401);
    assert!(identities(&state).await.is_empty());
    // The pending link needs the browser too.
    let resp =
        link_oidc_with_password(&app, &pending.without_cookie(), "owner", "password123").await;
    assert_eq!(resp.status(), 400);
    assert!(identities(&state).await.is_empty());

    let resp = link_oidc_with_password(&app, &pending, "owner", "password123").await;
    assert_eq!(resp.status(), 200);
    assert!(common::extract_cookie(&resp, "aster_access").is_some());
    assert_eq!(
        cleared_recovery_cookies(&resp),
        vec![pending.cookie_name.clone()]
    );
    let linked = identities(&state).await;
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].user_id, owner_id);
    assert_eq!(linked[0].subject, "existing-account-subject");
    assert_eq!(
        linked[0].email_snapshot.as_deref(),
        Some("owner@example.com")
    );
    assert!(only_flow(&state).await.consumed_at.is_some());
    assert_eq!(sessions_of(&state, owner_id).await, sessions_before + 1);

    server.stop(true).await;
}

#[actix_web::test]
async fn pending_link_for_a_verified_address_only_completes_for_its_account() {
    let (mock_provider, server, state, app, admin_token, owner_id, provider_key) =
        recovery_site!("wrong-account-subject");
    let other_id = admin_create_user!(
        app,
        admin_token,
        "other",
        "other@example.com",
        "password123"
    );

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "owner@example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;
    let resp = confirm_oidc_email_verification(&app, &token, Some(&browser)).await;
    let pending = oidc_link_pending_flow(&resp);

    let resp = link_oidc_with_password(&app, &pending, "other", "password123").await;
    assert_eq!(resp.status(), 403);
    assert!(common::extract_cookie(&resp, "aster_access").is_none());
    assert!(identities(&state).await.is_empty());
    assert_eq!(sessions_of(&state, other_id).await, 0);
    assert!(only_flow(&state).await.consumed_at.is_none());

    let resp = link_oidc_with_password(&app, &pending, "owner", "password123").await;
    assert_eq!(resp.status(), 200);
    assert_eq!(identities(&state).await[0].user_id, owner_id);

    server.stop(true).await;
}

#[actix_web::test]
async fn password_link_creates_no_identity_before_sign_in_completes() {
    let (mock_provider, server, state, app, _admin, owner_id, provider_key) =
        recovery_site!("password-link-subject");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);

    // Right password, other browser.
    let resp =
        link_oidc_with_password(&app, &browser.without_cookie(), "owner", "password123").await;
    assert_eq!(resp.status(), 400);
    assert!(common::extract_cookie(&resp, "aster_access").is_none());
    // Right browser, wrong password.
    let resp = link_oidc_with_password(&app, &browser, "owner", "wrong-password").await;
    assert_eq!(resp.status(), 401);
    // Right browser and password, but the account cannot sign in yet.
    let mut owner = user::Entity::find_by_id(owner_id)
        .one(state.writer_db())
        .await
        .expect("owner should query")
        .expect("owner should exist")
        .into_active_model();
    owner.email_verified_at = Set(None);
    owner
        .update(state.writer_db())
        .await
        .expect("owner should update");
    let resp = link_oidc_with_password(&app, &browser, "owner", "password123").await;
    assert_eq!(resp.status(), 403);
    assert!(common::extract_cookie(&resp, "aster_access").is_none());

    assert!(identities(&state).await.is_empty());
    assert_eq!(sessions_of(&state, owner_id).await, 0);
    assert!(only_flow(&state).await.consumed_at.is_none());

    server.stop(true).await;
}

#[actix_web::test]
async fn flows_from_before_the_binding_are_refused() {
    let (mock_provider, server, state, app, _admin, owner_id, provider_key) =
        recovery_site!("unbound-flow-subject");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "newcomer@example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;

    // What a row written before the binding column existed looks like.
    let mut flow = only_flow(&state).await.into_active_model();
    flow.browser_binding_hash = Set(None);
    flow.verification_token_hash = Set(None);
    let flow = flow
        .update(state.writer_db())
        .await
        .expect("flow should update");

    let resp = start_oidc_email_verification(&app, &browser, "newcomer@example.com").await;
    assert_eq!(resp.status(), 400);
    let resp = link_oidc_with_password(&app, &browser, "owner", "password123").await;
    assert_eq!(resp.status(), 400);
    assert_eq!(sessions_of(&state, owner_id).await, 0);

    // An unbound flow that already mailed a link: the link no longer signs anyone in.
    let mut flow = flow.into_active_model();
    flow.verification_token_hash = Set(Some(aster_forge_external_auth::normalize::token_hash(
        &token,
    )));
    flow.update(state.writer_db())
        .await
        .expect("flow should update");
    for holder in [Some(&browser), None] {
        let resp = confirm_oidc_email_verification(&app, &token, holder).await;
        assert_eq!(location(&resp), INVALID_REDIRECT);
        assert!(common::extract_cookie(&resp, "aster_access").is_none());
    }

    assert!(identities(&state).await.is_empty());
    assert!(only_flow(&state).await.consumed_at.is_none());

    server.stop(true).await;
}

#[actix_web::test]
async fn pending_link_commits_exactly_once() {
    let (mock_provider, server, state, app, _admin, owner_id, provider_key) =
        recovery_site!("exactly-once-subject");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);

    let (first, second) = futures::join!(
        link_oidc_with_password(&app, &browser, "owner", "password123"),
        link_oidc_with_password(&app, &browser, "owner", "password123"),
    );
    let mut statuses = [first.status().as_u16(), second.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 400], "one concurrent completion wins");
    // Replaying the finished flow links nothing more.
    let resp = link_oidc_with_password(&app, &browser, "owner", "password123").await;
    assert_eq!(resp.status(), 400);

    let linked = identities(&state).await;
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].user_id, owner_id);
    assert_eq!(sessions_of(&state, owner_id).await, 1);

    server.stop(true).await;
}

#[actix_web::test]
async fn pending_link_refuses_an_identity_taken_in_between() {
    let (mock_provider, server, state, app, admin_token, owner_id, provider_key) =
        recovery_site!("taken-identity-subject");
    let other_id = admin_create_user!(
        app,
        admin_token,
        "other",
        "other@example.com",
        "password123"
    );

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    let flow = only_flow(&state).await;
    external_auth_identity_repo::create_identity(
        state.writer_db(),
        external_auth_identity_repo::CreateExternalAuthIdentityInput {
            user_id: other_id,
            provider_id: flow.provider_id,
            identity_namespace: &flow.identity_namespace,
            subject: &flow.subject,
            email_snapshot: None,
            display_name_snapshot: None,
            now: SystemClock.now(),
        },
    )
    .await
    .expect("identity should create");

    let resp = link_oidc_with_password(&app, &browser, "owner", "password123").await;
    assert_eq!(resp.status(), 403);
    assert!(common::extract_cookie(&resp, "aster_access").is_none());
    let linked = identities(&state).await;
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].user_id, other_id);
    assert_eq!(sessions_of(&state, owner_id).await, 0);
    assert!(only_flow(&state).await.consumed_at.is_none());

    server.stop(true).await;
}

#[actix_web::test]
async fn start_answers_the_same_for_every_account_state() {
    let (mock_provider, server, state, app, admin_token, _owner, provider_key) =
        recovery_site!("uniform-start-subject");
    let disabled_id = admin_create_user!(
        app,
        admin_token,
        "disabled",
        "disabled@example.com",
        "password123"
    );
    disable_user(&state, disabled_id).await;
    let unverified_id = admin_create_user!(
        app,
        admin_token,
        "unverified",
        "unverified@example.com",
        "password123"
    );
    let mut unverified = user::Entity::find_by_id(unverified_id)
        .one(state.writer_db())
        .await
        .expect("user should query")
        .expect("user should exist")
        .into_active_model();
    unverified.email_verified_at = Set(None);
    unverified
        .update(state.writer_db())
        .await
        .expect("user should update");
    state.runtime_config.apply(common::system_config_model(
        aster_yggdrasil::config::auth_runtime::AUTH_ALLOW_USER_REGISTRATION_KEY,
        "false",
    ));
    let mails_before = sent_mail_count(&state).await;

    let mut bodies = Vec::new();
    for (index, email) in [
        "owner@example.com",
        "disabled@example.com",
        "unverified@example.com",
        "nobody@example.com",
    ]
    .into_iter()
    .enumerate()
    {
        mock_provider.set_subject(&format!("uniform-start-subject-{index}"));
        let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
        let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
        let browser = oidc_email_required_flow(&resp);
        let resp = start_oidc_email_verification(&app, &browser, email).await;
        assert_eq!(resp.status(), 200, "{email}");
        bodies.push(test::read_body(resp).await);
    }
    assert!(bodies.windows(2).all(|pair| pair[0] == pair[1]));
    // The account state is applied at confirm, by the initiating browser only.
    assert_eq!(sent_mail_count(&state).await, mails_before + 4);

    server.stop(true).await;
}

#[actix_web::test]
async fn verification_mail_cooldowns_per_address_and_per_identity() {
    let (mock_provider, server, state, app, _admin, _owner, provider_key) =
        recovery_site!("cooldown-subject-a");
    let mails_before = sent_mail_count(&state).await;

    // A second identity asking for the same address within the cooldown gets the same answer
    // and no second mail.
    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let first = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &first, "target@example.com").await;
    mock_provider.set_subject("cooldown-subject-b");
    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let second = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &second, "target@example.com").await;
    assert_eq!(sent_mail_count(&state).await, mails_before + 1);

    // The same identity asking again within the cooldown, for any address, is refused.
    mock_provider.set_subject("cooldown-subject-a");
    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let again = oidc_email_required_flow(&resp);
    let resp = start_oidc_email_verification(&app, &again, "elsewhere@example.com").await;
    assert_eq!(resp.status(), 429);
    let body: Value = test::read_body_json(resp).await;
    assert_ne!(body["code"], "success");
    assert_eq!(sent_mail_count(&state).await, mails_before + 1);

    server.stop(true).await;
}
