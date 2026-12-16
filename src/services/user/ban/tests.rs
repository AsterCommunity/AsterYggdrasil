//! A ban's effectiveness is decided with the clock read under the ban's lock (AsterForge's D1
//! rule): at the start and expiry boundaries, a reading taken before the wait would decide the
//! other way.

use std::sync::Arc;

use aster_forge_db::clock::{Clock, WaitBound};
use aster_forge_db::transaction::with_transaction;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::user::UserRole;
use chrono::{DateTime, Duration, Utc};
use tokio::sync::Notify;

use super::{CreateUserBanInput, UserBanInfo, create_user_ban, revoke_user_ban};
use crate::api::error_code::AsterErrorCode;
use crate::errors::Result;
use crate::runtime::{AppState, test_support};

/// A state on a manual clock, an administrator and a target account.
async fn manual_clock_state() -> (AppState, ManualClock, i64, i64) {
    let manual = ManualClock::new(
        crate::runtime::clock::system_clock()
            .now_unlocked(WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let database =
        test_support::connect_in_memory_with_clock(Clock::new(Arc::new(manual.clone()))).await;
    let state =
        test_support::setup_state_with_config(database, Arc::new(crate::config::Config::default()))
            .await;
    let admin = test_support::create_account(
        &state,
        "ban-admin",
        "ban-admin@example.test",
        UserRole::Admin,
    )
    .await;
    let target = test_support::create_account(
        &state,
        "ban-target",
        "ban-target@example.test",
        UserRole::User,
    )
    .await;
    (state, manual, admin.id(), target.id())
}

fn reading(manual: &ManualClock) -> DateTime<Utc> {
    Clock::new(Arc::new(manual.clone()))
        .now_unlocked(WaitBound::NoLock)
        .expect("the manual clock should read")
}

async fn ban(
    state: &AppState,
    admin: i64,
    target: i64,
    starts_at: DateTime<Utc>,
    expires_at: Option<DateTime<Utc>>,
) -> UserBanInfo {
    create_user_ban(
        state,
        admin,
        CreateUserBanInput {
            target_user_id: target,
            scopes: vec![capability::texture::UPLOAD],
            reason: "clock boundary".to_string(),
            public_reason: None,
            admin_note: None,
            starts_at: Some(starts_at),
            expires_at,
        },
    )
    .await
    .expect("the ban should be created")
}

/// Revokes `ban_id` while another transaction holds the test database's one connection, and sets
/// the clock to `during_wait` before letting the revocation through.
async fn revoke_after_a_wait(
    state: &AppState,
    manual: &ManualClock,
    admin: i64,
    ban_id: i64,
    during_wait: DateTime<Utc>,
) -> Result<UserBanInfo> {
    let held = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let holder = tokio::spawn({
        let writer = state.writer_db().clone();
        let (held, release) = (Arc::clone(&held), Arc::clone(&release));
        async move {
            with_transaction(&writer, async |_txn| -> Result<()> {
                held.notify_one();
                release.notified().await;
                Ok(())
            })
            .await
        }
    });
    held.notified().await;
    let revocation = tokio::spawn({
        let state = state.clone();
        async move { revoke_user_ban(&state, admin, ban_id, None).await }
    });
    // Let the revocation reach the pool and wait for the held connection.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    manual.set(during_wait);
    release.notify_one();
    holder.await.unwrap().unwrap();
    revocation.await.unwrap()
}

/// A ban that starts while the revocation waits is effective under the lock: revoked.
#[tokio::test]
async fn a_ban_starting_during_the_wait_is_revoked() {
    let (state, manual, admin, target) = manual_clock_state().await;
    let starts_at = reading(&manual) + Duration::minutes(1);
    let created = ban(&state, admin, target, starts_at, None).await;
    assert!(!created.effective);

    let revoked = revoke_after_a_wait(&state, &manual, admin, created.id, starts_at)
        .await
        .expect("the ban started under the lock, so it is revocable");
    assert!(!revoked.effective);
}

/// A ban that expires while the revocation waits is no longer effective under the lock.
#[tokio::test]
async fn a_ban_expiring_during_the_wait_is_not_revoked() {
    let (state, manual, admin, target) = manual_clock_state().await;
    let now = reading(&manual);
    let expires_at = now + Duration::minutes(1);
    let created = ban(
        &state,
        admin,
        target,
        now - Duration::minutes(1),
        Some(expires_at),
    )
    .await;
    assert!(created.effective);

    let error = revoke_after_a_wait(&state, &manual, admin, created.id, expires_at)
        .await
        .expect_err("the ban expired under the lock");
    assert_eq!(error.api_error_code(), AsterErrorCode::UserBanNotActive);
}

/// Deletes `target` as an administrator, leaving the purge queued.
async fn delete(state: &AppState, target: i64) {
    crate::services::user::admin::delete_user(
        state,
        aster_forge_auth::sessions::Actor::Offline,
        target,
        &crate::services::ops::audit::AuditRequestInfo {
            ip_address: None,
            user_agent: None,
        },
    )
    .await
    .expect("the target is deleted");
}

async fn ban_refusal(state: &AppState, admin: i64, target: i64) -> crate::errors::AsterError {
    create_user_ban(
        state,
        admin,
        CreateUserBanInput {
            target_user_id: target,
            scopes: vec![capability::texture::UPLOAD],
            reason: "deleted target".to_string(),
            public_reason: None,
            admin_note: None,
            starts_at: None,
            expires_at: None,
        },
    )
    .await
    .expect_err("only a live account can be banned")
}

/// A deleted account still has its profile row until its purge, but it is not banned: only a
/// live account can be.
#[tokio::test]
async fn a_deleted_account_is_not_found_for_a_ban() {
    let (state, _manual, admin, target) = manual_clock_state().await;
    delete(&state, target).await;

    let error = ban_refusal(&state, admin, target).await;
    assert_eq!(error.api_error_code(), AsterErrorCode::NotFound);
}

/// A purged account is not found for a ban either.
#[tokio::test]
async fn a_purged_account_is_not_found_for_a_ban() {
    let (state, _manual, admin, target) = manual_clock_state().await;
    delete(&state, target).await;
    crate::services::ops::task::test_support::run_due(&state).await;

    let error = ban_refusal(&state, admin, target).await;
    assert_eq!(error.api_error_code(), AsterErrorCode::NotFound);
}
