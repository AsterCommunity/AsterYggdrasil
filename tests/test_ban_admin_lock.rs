//! Ban writes take Forge's administrative lock first (the target and the acting administrator),
//! then the target's profile row, then the ban row: the acting session is judged under the lock,
//! and a ban serializes with the target's deletion on the account row.

#[macro_use]
mod common;

use aster_forge_auth::accounts::lifecycle::NameAfterDeletion;
use aster_forge_auth::flows::AccountDeletion;
use aster_forge_auth::sessions::{Actor, AdminLock, Recency};
use aster_forge_auth::{AccountId, AuthConnection};
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::{account_profile_repo, user_ban_repo};
use aster_yggdrasil::errors::Result;
use aster_yggdrasil::runtime::{AccountRuntimeState as _, AppState};
use aster_yggdrasil::services::ops::audit::AuditRequestInfo;
use aster_yggdrasil::services::user::admin::{delete_user, revoke_user_sessions};
use aster_yggdrasil::services::user::ban::{
    CreateUserBanInput, UpdateUserBanInput, UserBanInfo, create_user_ban, revoke_user_ban,
    update_user_ban,
};
use aster_yggdrasil::types::permission::capability;
use aster_yggdrasil::types::user::UserRole;
use common::row_locks::{DEADLINE, database_url, extra_connection, until_waiting};
use sea_orm::DbBackend;
use tokio::sync::oneshot;
use tokio::time::timeout;

fn info() -> AuditRequestInfo {
    AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    }
}

async fn target(state: &AppState) -> i64 {
    common::accounts::create_account(
        state,
        "ban-target",
        "ban-target@example.test",
        UserRole::User,
    )
    .await
    .id()
}

fn ban_input(target: i64) -> CreateUserBanInput {
    CreateUserBanInput {
        target_user_id: target,
        scopes: vec![capability::texture::UPLOAD],
        reason: "account lock".to_string(),
        public_reason: None,
        admin_note: None,
        starts_at: None,
        expires_at: None,
    }
}

/// A state on a backend that locks rows; `None` on SQLite.
async fn row_locking_state() -> Option<AppState> {
    let state = common::setup().await;
    (state.writer_db().get_database_backend() != DbBackend::Sqlite).then_some(state)
}

/// The target's deletion holds its account when the ban arrives: the ban waits for the account
/// row, and once the deletion commits there is no live account left to ban.
#[tokio::test]
async fn a_ban_after_a_committed_deletion_finds_no_account() {
    let Some(state) = row_locking_state().await else {
        return;
    };
    let target = target(&state).await;
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;

    let (locked, is_locked) = oneshot::channel();
    let (release, released) = oneshot::channel::<()>();
    let deletion = tokio::spawn({
        let state = state.clone();
        async move {
            with_transaction(
                &AuthConnection::new(&holder),
                async move |auth| -> Result<AccountDeletion> {
                    let kernel = state.accounts();
                    let AdminLock::Held(held) = kernel
                        .accounts()
                        .lock_for_admin(auth, &Actor::Offline, AccountId::new(target), Recency::Any)
                        .await?
                    else {
                        panic!("the target is live");
                    };
                    locked.send(()).expect("the test waits for the lock");
                    released.await.expect("the test releases the deletion");
                    Ok(kernel
                        .flows()
                        .delete_account_in(held, NameAfterDeletion::Release, &info())
                        .await?)
                },
            )
            .await
        }
    });
    timeout(DEADLINE, is_locked)
        .await
        .expect("the deletion should lock the account in time")
        .expect("the deletion reports the lock");

    let ban = tokio::spawn({
        let state = state.clone();
        async move { create_user_ban(&state, Actor::Offline, ban_input(target)).await }
    });
    until_waiting(&probe, 1).await;
    release.send(()).expect("the deletion waits for release");

    let deleted = timeout(DEADLINE, deletion)
        .await
        .expect("the deletion should commit in time")
        .expect("the deletion task should not panic")
        .expect("the deletion should commit");
    assert!(matches!(deleted, AccountDeletion::Deleted(_)));
    let error = timeout(DEADLINE, ban)
        .await
        .expect("the ban should finish once the account is released")
        .expect("the ban task should not panic")
        .expect_err("a deleted account is not banned");
    assert_eq!(error.api_error_code(), AsterErrorCode::UserNotFound);
}

/// The ban holds the target's account when the deletion arrives: the deletion waits for the
/// account row until the ban commits, then deletes the account the ban was written for.
#[tokio::test]
async fn a_deletion_waits_for_a_ban_holding_the_account() {
    let Some(state) = row_locking_state().await else {
        return;
    };
    let target = target(&state).await;
    // The deletion runs on another instance: the state's pool has one connection, which the ban
    // holds while it waits.
    let peer = common::connect_peer_instance(&database_url(&state)).await;
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;

    // The holder keeps the target's profile row, so the ban stops after the account lock.
    let (locked, is_locked) = oneshot::channel();
    let (release, released) = oneshot::channel::<()>();
    let profile_holder = tokio::spawn(async move {
        with_transaction(&holder, async move |txn| -> Result<()> {
            let _profile = account_profile_repo::lock_by_id(txn, target)
                .await?
                .expect("the target has its profile row");
            locked.send(()).expect("the test waits for the lock");
            released.await.expect("the test releases the profile row");
            Ok(())
        })
        .await
    });
    timeout(DEADLINE, is_locked)
        .await
        .expect("the holder should lock the profile row in time")
        .expect("the holder reports the lock");

    let ban = tokio::spawn({
        let state = state.clone();
        async move { create_user_ban(&state, Actor::Offline, ban_input(target)).await }
    });
    until_waiting(&probe, 1).await;
    let deletion =
        tokio::spawn(async move { delete_user(&peer, Actor::Offline, target, &info()).await });
    // The ban waits for the profile row while it holds the account; the deletion waits for the
    // account.
    until_waiting(&probe, 2).await;
    release.send(()).expect("the holder waits for release");

    timeout(DEADLINE, profile_holder)
        .await
        .expect("the holder should commit in time")
        .expect("the holder task should not panic")
        .expect("the holder should commit");
    let ban: UserBanInfo = timeout(DEADLINE, ban)
        .await
        .expect("the ban should finish once the profile row is released")
        .expect("the ban task should not panic")
        .expect("the account was live when the ban locked it");
    timeout(DEADLINE, deletion)
        .await
        .expect("the deletion should finish once the ban commits")
        .expect("the deletion task should not panic")
        .expect("the deletion should commit after the ban");

    // The ban committed before the deletion: its row stays until the purge removes the
    // account's content.
    assert!(
        user_ban_repo::find_by_id(state.writer_db(), ban.id)
            .await
            .expect("the ban should read")
            .is_some()
    );
    assert!(
        state
            .accounts()
            .accounts()
            .find_in(state.writer_db(), AccountId::new(target))
            .await
            .expect("the account should read")
            .is_none(),
        "the account is deleted"
    );
}

/// A request carrying `access`, as Forge's client-address middleware leaves it.
fn signed_in_request(access: &str) -> actix_web::HttpRequest {
    use actix_web::HttpMessage as _;
    use aster_forge_utils::net::{OriginFields, Scheme, TrustedProxies};

    let request = actix_web::test::TestRequest::default()
        .insert_header(common::bearer_header(access))
        .to_http_request();
    let peer = std::net::IpAddr::from([198, 51, 100, 7]);
    let trusted = TrustedProxies::default();
    request
        .extensions_mut()
        .insert(trusted.client_address(peer, []));
    request.extensions_mut().insert(trusted.request_origin(
        peer,
        OriginFields {
            scheme: Scheme::Http,
            host: Some("panel.test"),
            forwarded_proto: None,
            forwarded_host: None,
        },
    ));
    request
}

/// An administrator whose session ended after the request was authenticated is asked to sign
/// in again by every ban write: Forge judges the session again under the account locks.
#[actix_web::test]
async fn ban_writes_with_a_revoked_session_ask_to_sign_in_again() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let request = signed_in_request(&access);
    let proof = aster_yggdrasil::services::auth::local::current_user(&state, &request)
        .await
        .expect("the administrator is signed in")
        .proof()
        .expect("the session proves its account");
    let target = target(&state).await;
    let ban = create_user_ban(&state, Actor::Offline, ban_input(target))
        .await
        .expect("the ban is created");

    revoke_user_sessions(&state, Actor::Offline, proof.account().get(), &info())
        .await
        .expect("the administrator's sessions end");

    let refusals = [
        create_user_ban(&state, Actor::Session(&proof), ban_input(target))
            .await
            .expect_err("create judges the session"),
        update_user_ban(
            &state,
            Actor::Session(&proof),
            ban.id,
            UpdateUserBanInput::default(),
        )
        .await
        .expect_err("update judges the session"),
        revoke_user_ban(&state, Actor::Session(&proof), ban.id, None)
            .await
            .expect_err("revoke judges the session"),
    ];
    for error in refusals {
        assert_eq!(error.api_error_code(), AsterErrorCode::AuthSignInAgain);
    }
}
