//! Integration tests: external-auth recovery is bound to the browser that started it, and a
//! verified address of an existing account links only when that account signs in.

#[macro_use]
mod common;

mod external_auth;

use crate::common::clock::wall_now;
use actix_web::test;
use aster_forge_crypto::TokenHash;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::db::repository::{
    external_auth_email_verification_flow_repo, external_auth_identity_repo, user_repo,
};
use aster_yggdrasil::entities::{
    auth_session, external_auth_email_verification_flow, external_auth_identity,
    external_auth_provider, user,
};
use chrono::{DateTime, TimeDelta, Utc};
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
    // A guessed value is no proof, under this flow's cookie name or another one.
    let forged = RecoveryBrowser {
        cookie_value: "forged-proof".to_string(),
        ..browser.clone()
    };
    let foreign = RecoveryBrowser {
        cookie_name: format!("{RECOVERY_COOKIE_PREFIX}{}", "0".repeat(64)),
        ..forged.clone()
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
    flow.verification_token_hash = Set(Some(TokenHash::of(&token).into()));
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
            now: wall_now(),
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

#[actix_web::test]
async fn confirm_link_still_works_after_a_lost_response() {
    let (mock_provider, server, state, app, _admin, owner_id, provider_key) =
        recovery_site!("lost-response-subject");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "owner@example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;
    let first = oidc_link_pending_flow(
        &confirm_oidc_email_verification(&app, &token, Some(&browser)).await,
    );

    // The browser never received that response: it still holds only the first cookie.
    let resp = confirm_oidc_email_verification(&app, &token, Some(&browser)).await;
    let second = oidc_link_pending_flow(&resp);
    assert_eq!(
        cleared_recovery_cookies(&resp),
        vec![browser.cookie_name.clone()]
    );
    assert_ne!(second.flow_token, first.flow_token);
    assert_eq!(second.cookie_value, browser.cookie_value);

    // Only the newest link continues.
    let resp = link_oidc_with_password(&app, &first, "owner", "password123").await;
    assert_eq!(resp.status(), 400);
    let resp = link_oidc_with_password(&app, &second, "owner", "password123").await;
    assert_eq!(resp.status(), 200);
    assert_eq!(identities(&state).await[0].user_id, owner_id);

    server.stop(true).await;
}

#[actix_web::test]
async fn confirm_refuses_an_address_the_domain_policy_no_longer_allows() {
    let (mock_provider, server, state, app, _admin, owner_id, provider_key) =
        recovery_site!("domain-change-subject");

    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "owner@example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;
    let before = only_flow(&state).await;

    let mut provider = external_auth_provider::Entity::find_by_id(before.provider_id)
        .one(state.writer_db())
        .await
        .expect("provider should query")
        .expect("provider should exist")
        .into_active_model();
    provider.allowed_domains = Set(Some("[\"elsewhere.example\"]".to_string()));
    provider
        .update(state.writer_db())
        .await
        .expect("provider should update");

    let resp = confirm_oidc_email_verification(&app, &token, Some(&browser)).await;
    assert_oidc_error_redirect(&resp);
    assert!(recovery_set_cookies(&resp).is_empty());
    let after = only_flow(&state).await;
    assert_eq!(
        after.flow_token_hash, before.flow_token_hash,
        "nothing moved on"
    );
    assert!(after.consumed_at.is_none());
    assert!(identities(&state).await.is_empty());
    assert_eq!(sessions_of(&state, owner_id).await, 0);

    server.stop(true).await;
}

/// An admin disables the provider after confirm checked it and before provisioning begins (a
/// pause point holds confirm there). Provisioning rechecks the locked provider and refuses: no
/// account, no identity, and the flow stays unconsumed. Driven by `Scenario::spawn_local`;
/// deterministic on every backend.
#[actix_web::test]
async fn confirm_rechecks_a_provider_disabled_before_provisioning() {
    use aster_forge_db::interleave::Scenario;
    use aster_yggdrasil::services::auth::external;

    let (mock_provider, server, state, app, _admin, _owner, provider_key) =
        recovery_site!("disabled-before-provisioning-subject");
    let users_before = user::Entity::find()
        .count(state.writer_db())
        .await
        .expect("users should count");
    let state_value = start_oidc_login(&app, &mock_provider, &provider_key, "/").await;
    let resp = finish_oidc_callback(&app, &provider_key, &state_value).await;
    let browser = oidc_email_required_flow(&resp);
    assert_start_oidc_email_verification_ok(&app, &browser, "newcomer@example.com").await;
    let token = latest_oidc_email_verification_token(&state).await;
    let flow = only_flow(&state).await;

    let scenario = Scenario::new();
    let before_provisioning = scenario
        .arm("external_auth.confirm.before_provisioning")
        .expect("pause point should arm");
    let confirm = {
        let state = state.clone();
        let browser = browser.clone();
        scenario.spawn_local("confirm", async move {
            let key = browser
                .cookie_name
                .strip_prefix(RECOVERY_COOKIE_PREFIX)
                .expect("binding cookie should carry the prefix")
                .to_string();
            let proofs = external::RecoveryBrowserProofs::from_pairs([(
                key.as_str(),
                browser.cookie_value.as_str(),
            )]);
            external::confirm_email_verification(&state, &token, &proofs)
                .await
                .err()
        })
    };
    let waiting = before_provisioning
        .reached()
        .await
        .expect("confirm should reach provisioning");
    let mut provider = external_auth_provider::Entity::find_by_id(flow.provider_id)
        .one(state.writer_db())
        .await
        .expect("provider should query")
        .expect("provider should exist")
        .into_active_model();
    provider.enabled = Set(false);
    provider
        .update(state.writer_db())
        .await
        .expect("provider should update");
    waiting.release();
    let error = confirm
        .join()
        .await
        .expect("confirm should finish")
        .expect("a provider disabled before provisioning must be refused");

    assert_eq!(
        error.api_error_code(),
        aster_yggdrasil::api::error_code::AsterErrorCode::Forbidden
    );
    assert!(identities(&state).await.is_empty());
    assert_eq!(
        user::Entity::find()
            .count(state.writer_db())
            .await
            .expect("users should count"),
        users_before
    );
    assert!(only_flow(&state).await.consumed_at.is_none());

    server.stop(true).await;
}

/// Inserts a recovery flow for `subject` bound to a fresh browser proof, and returns that
/// browser. Mirrors what the provider callback stores.
async fn bound_flow(
    state: &aster_yggdrasil::runtime::AppState,
    provider_id: i64,
    subject: &str,
    expires_at: DateTime<Utc>,
) -> (
    external_auth_email_verification_flow::Model,
    RecoveryBrowser,
) {
    let flow_token = format!("oev_{subject}");
    let proof = format!("{subject}-browser-proof");
    let flow = external_auth_email_verification_flow::ActiveModel {
        provider_id: Set(provider_id),
        identity_namespace: Set("https://issuer.example.test".to_string()),
        subject: Set(subject.to_string()),
        target_email: Set(None),
        display_name_snapshot: Set(None),
        preferred_username_snapshot: Set(None),
        return_path: Set(None),
        flow_token_hash: Set(TokenHash::of(&flow_token).into()),
        browser_binding_hash: Set(Some(TokenHash::of(&proof).into())),
        verification_token_hash: Set(None),
        email_requested_at: Set(None),
        created_at: Set(wall_now()),
        expires_at: Set(expires_at),
        consumed_at: Set(None),
        ..Default::default()
    }
    .insert(state.writer_db())
    .await
    .expect("flow should insert");
    let browser = RecoveryBrowser {
        cookie_name: format!(
            "{RECOVERY_COOKIE_PREFIX}{}",
            TokenHash::of(&flow_token).as_str()
        ),
        flow_token,
        cookie_value: proof,
    };
    (flow, browser)
}

/// The completion has locked the account and the flow and waits for the provider row (a pause
/// point stands in for the wait); the flow expires meanwhile. The completion must read the clock
/// after that lock and refuse. Driven by `Scenario::spawn_local`, since the service holds an
/// `HttpRequest`, which is not `Send`; deterministic on every backend.
#[actix_web::test]
async fn pending_link_that_expires_while_waiting_on_the_provider_is_not_consumed() {
    use aster_forge_db::interleave::Scenario;
    use aster_yggdrasil::services::auth::external;

    let base = common::setup().await;
    let start = wall_now();
    let clock = ManualClock::new(start);
    let state = common::rebuild_state(&base, |parts| {
        parts.clock = aster_forge_db::clock::Clock::new(std::sync::Arc::new(clock.clone()));
    });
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
    let provider = oidc_external_auth_provider_model(
        "expiry-race",
        "https://issuer.example.test",
        true,
        "openid email profile",
    )
    .insert(state.writer_db())
    .await
    .expect("provider should insert");
    let (flow, browser) = bound_flow(
        &state,
        provider.id,
        "expiry-race-subject",
        start + TimeDelta::minutes(5),
    )
    .await;

    let scenario = Scenario::new();
    let before_provider_lock = scenario
        .arm("external_auth.pending_link.before_provider_lock")
        .expect("pause point should arm");
    let completion = {
        let state = state.clone();
        scenario.spawn_local("password link", async move {
            let req = test::TestRequest::default()
                .peer_addr("127.0.0.1:12345".parse().unwrap())
                .to_http_request();
            let proof = external::RecoveryBrowserProof::from_cookie_value(&browser.cookie_value);
            external::link_with_password(
                &state,
                external::ExternalAuthPasswordLinkRequest {
                    flow_token: browser.flow_token.clone(),
                    identifier: "owner".to_string(),
                    password: "password123".to_string(),
                },
                Some(&proof),
                &req,
            )
            .await
            .err()
        })
    };
    let waiting = before_provider_lock
        .reached()
        .await
        .expect("the completion should reach the provider lock");
    clock.advance(TimeDelta::minutes(10));
    waiting.release();
    let error = completion
        .join()
        .await
        .expect("the completion should finish")
        .expect("a flow that expired during the wait must be refused");

    assert_eq!(
        error.api_error_code(),
        aster_yggdrasil::api::error_code::AsterErrorCode::ContactVerificationInvalid
    );
    assert!(identities(&state).await.is_empty());
    assert_eq!(sessions_of(&state, owner_id).await, 0);
    let flow = external_auth_email_verification_flow::Entity::find_by_id(flow.id)
        .one(state.writer_db())
        .await
        .expect("flow should query")
        .expect("flow should exist");
    assert!(
        flow.consumed_at.is_none(),
        "an expired flow is never consumed"
    );
}

/// Needs row-level write concurrency (PostgreSQL, MySQL): a rival transaction holds the account
/// row while it replaces the flow token. SQLite ordering is structural: write transactions take
/// the writer lock at BEGIN IMMEDIATE, so nothing else writes between the completion's reads and
/// its commit.
#[actix_web::test]
async fn password_link_under_a_replaced_flow_token_is_refused() {
    use aster_forge_db::lock_wait::{Session, wait_for_lock_waiter};

    let (state, peer, _guard) = common::setup_instance_pair().await;
    // The request runs on this instance's single connection; SQLite has no session to observe.
    let Some(session) = Session::of(state.writer_db())
        .await
        .expect("the request session should be read")
    else {
        return;
    };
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
    let provider = oidc_external_auth_provider_model(
        "token-race",
        "https://issuer.example.test",
        true,
        "openid email profile",
    )
    .insert(state.writer_db())
    .await
    .expect("provider should insert");
    let (flow, browser) = bound_flow(
        &state,
        provider.id,
        "token-race-subject",
        wall_now() + TimeDelta::minutes(5),
    )
    .await;

    // A confirm replaces the flow token while the request, which looked the flow up by the old
    // token, waits for the account row.
    let rival = aster_forge_db::transaction::begin(peer.writer_db())
        .await
        .expect("rival should begin");
    assert!(
        user_repo::lock_by_id(&rival, owner_id)
            .await
            .expect("rival should lock the account")
            .is_some(),
        "the account should exist"
    );
    assert!(
        external_auth_email_verification_flow_repo::replace_flow_token(
            &rival,
            flow.id,
            &flow.flow_token_hash,
            TokenHash::of("oev_replacement").as_str(),
            wall_now(),
        )
        .await
        .expect("token should be replaced")
    );
    let mut request = std::pin::pin!(link_oidc_with_password(
        &app,
        &browser,
        "owner",
        "password123"
    ));
    // Both instance pools are busy (the request and the rival), so observe on a third connection.
    let observer = aster_yggdrasil::db::open_database(
        &state.config.database_config().expect("database config"),
        &aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .expect("the observer should connect")
    .writer()
    .clone();
    wait_for_lock_waiter(
        &observer,
        &[session],
        &mut request,
        "the password link waits for the rival's account lock",
    )
    .await;
    aster_forge_db::transaction::commit(rival)
        .await
        .expect("rival should commit");
    let resp = request.await;

    assert_eq!(resp.status(), 400);
    assert!(common::extract_cookie(&resp, "aster_access").is_none());
    assert!(identities(&state).await.is_empty());
    assert_eq!(sessions_of(&state, owner_id).await, 0);
    assert!(only_flow(&state).await.consumed_at.is_none());
}
