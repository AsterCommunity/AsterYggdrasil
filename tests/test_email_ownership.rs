//! Email ownership is decided by the confirmed address only: a pending change
//! reserves nothing, the unique index on `users.email` decides who owns an
//! address, and starting a change never reveals whether an address is
//! registered. Runs on the configured backend
//! (`ASTER_TEST_DATABASE_BACKEND=sqlite|postgres|mysql`).

#[macro_use]
mod common;

use aster_forge_auth::verification::CooldownSubject;
use aster_forge_utils::time::ManualClock;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::config::auth_runtime::RuntimeContactVerificationPolicy;
use aster_yggdrasil::db::repository::user_repo;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::auth::local::{self, EmailChangeOutcome};
use aster_yggdrasil_model::types::user::UserRole;
use chrono::{DateTime, TimeDelta, Utc};

async fn create_user(state: &AppState, username: &str, email: &str) -> i64 {
    let hash = local::hash_password_with_runtime(state, "password1234")
        .await
        .unwrap();
    user_repo::create(
        state.writer_db(),
        common::clock::wall_now(),
        username,
        email,
        &hash,
        UserRole::User,
    )
    .await
    .unwrap()
    .id
}

/// Starts an email change and returns the link mailed for it, if one was.
async fn request_change(
    state: &AppState,
    clock: &ManualClock,
    user_id: i64,
    address: &str,
) -> Option<String> {
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender).unwrap();
    common::flush_mail_outbox(state).await;
    let before = sender.messages().len();
    match local::request_email_change(state, user_id, address)
        .await
        .unwrap()
    {
        EmailChangeOutcome::Requested(info) => {
            assert_eq!(
                info.pending_email.as_deref(),
                Some(address.trim().to_ascii_lowercase().as_str())
            );
        }
        EmailChangeOutcome::CoolingDown { .. } => panic!("unexpected cooldown"),
    }
    common::auth::clear_verification_cooldowns(state, clock);
    common::flush_mail_outbox(state).await;
    let messages = sender.messages();
    let message = messages.get(before..)?.last()?;
    common::extract_token_from_mail_message(message, "token=")
}

async fn email_of(state: &AppState, user_id: i64) -> String {
    user_repo::find_by_id(state.writer_db(), user_id)
        .await
        .unwrap()
        .email
}

#[actix_web::test]
async fn a_pending_change_reserves_nothing_and_the_first_confirmation_wins() {
    let (state, clock) = common::auth::with_manual_clock(&common::setup().await).await;
    let alice = create_user(&state, "alice", "alice@example.test").await;
    let link = request_change(&state, &clock, alice, "shared@example.test")
        .await
        .expect("a free address gets a link");

    // The address is free for anyone else until it is confirmed.
    let bob = create_user(&state, "bob", "shared@example.test").await;
    assert_eq!(email_of(&state, bob).await, "shared@example.test");

    let error = local::confirm_contact_verification(&state, &link)
        .await
        .expect_err("the address is owned now");
    assert_eq!(error.api_error_code(), AsterErrorCode::AuthEmailExists);
    let alice_row = user_repo::find_by_id(state.writer_db(), alice)
        .await
        .unwrap();
    assert_eq!(alice_row.email, "alice@example.test", "no partial state");
    assert_eq!(
        alice_row.pending_email.as_deref(),
        Some("shared@example.test")
    );
}

#[actix_web::test]
async fn an_owned_address_gets_a_notice_and_the_same_answer_as_a_free_one() {
    let (state, clock) = common::auth::with_manual_clock(&common::setup().await).await;
    let alice = create_user(&state, "alice", "alice@example.test").await;
    create_user(&state, "bob", "bob@example.test").await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender).unwrap();

    let free_link = request_change(&state, &clock, alice, "free@example.test")
        .await
        .expect("a free address gets a link");
    let owned = request_change(&state, &clock, alice, " BOB@Example.test ").await;
    assert!(owned.is_none(), "an owned address never gets a link");
    let notice = sender.last_message().unwrap();
    assert_eq!(notice.to.address, "bob@example.test");
    assert!(notice.subject.contains("Tried to Use Your Email Address"));
    assert_eq!(email_of(&state, alice).await, "alice@example.test");

    // The earlier link to the free address was revoked by the newer request.
    let error = local::confirm_contact_verification(&state, &free_link)
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ContactVerificationInvalid
    );
}

#[actix_web::test]
async fn concurrent_confirmations_of_one_address_have_exactly_one_winner() {
    let (state, clock) = common::auth::with_manual_clock(&common::setup().await).await;
    let alice = create_user(&state, "alice", "alice@example.test").await;
    let bob = create_user(&state, "bob", "bob@example.test").await;
    let alice_link = request_change(&state, &clock, alice, "contested@example.test")
        .await
        .unwrap();
    let bob_link = request_change(&state, &clock, bob, "contested@example.test")
        .await
        .unwrap();

    let (first, second) = tokio::join!(
        local::confirm_contact_verification(&state, &alice_link),
        local::confirm_contact_verification(&state, &bob_link),
    );
    let outcomes = [first, second];
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    let loser = outcomes
        .iter()
        .find_map(|outcome| outcome.as_ref().err())
        .unwrap();
    assert_eq!(loser.api_error_code(), AsterErrorCode::AuthEmailExists);
    let owners = [email_of(&state, alice).await, email_of(&state, bob).await];
    assert_eq!(
        owners
            .iter()
            .filter(|email| *email == "contested@example.test")
            .count(),
        1
    );
}

#[actix_web::test]
async fn a_pending_address_never_resolves_a_login_or_a_reset() {
    let (state, clock) = common::auth::with_manual_clock(&common::setup().await).await;
    let app = create_test_app!(state.clone());
    let alice = create_user(&state, "alice", "alice@example.test").await;
    request_change(&state, &clock, alice, "pending@example.test")
        .await
        .unwrap();

    let req = actix_web::test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "pending@example.test",
            "password": "password1234"
        }))
        .to_request();
    assert_eq!(actix_web::test::call_service(&app, req).await.status(), 401);

    let reset = local::request_password_reset(&state, "pending@example.test")
        .await
        .unwrap();
    assert!(
        reset.user.is_none(),
        "no account is resolved by a pending address"
    );
}

#[actix_web::test]
async fn links_are_bound_to_their_purpose_used_once_and_superseded() {
    let (state, clock) = common::auth::with_manual_clock(&common::setup().await).await;
    let alice = create_user(&state, "alice", "alice@example.test").await;
    let old_link = request_change(&state, &clock, alice, "first@example.test")
        .await
        .unwrap();
    let new_link = request_change(&state, &clock, alice, "second@example.test")
        .await
        .unwrap();

    // The older link is dead once a newer change was requested.
    let error = local::confirm_contact_verification(&state, &old_link)
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ContactVerificationInvalid
    );

    // A reset link cannot confirm an email change, nor the other way round.
    common::flush_mail_outbox(&state).await;
    local::request_password_reset(&state, "alice@example.test")
        .await
        .unwrap();
    common::flush_mail_outbox(&state).await;
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender).unwrap();
    let reset_link =
        common::extract_token_from_mail_message(&sender.last_message().unwrap(), "token=").unwrap();
    let error = local::confirm_contact_verification(&state, &reset_link)
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ContactVerificationInvalid
    );
    let error = local::confirm_password_reset(&state, &new_link, "anotherpassword1")
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ContactVerificationInvalid
    );

    // The live link confirms once; a replay is refused.
    let confirmed = local::confirm_contact_verification(&state, &new_link)
        .await
        .unwrap();
    assert_eq!(confirmed.target, "second@example.test");
    assert_eq!(email_of(&state, alice).await, "second@example.test");
    let error = local::confirm_contact_verification(&state, &new_link)
        .await
        .unwrap_err();
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::ContactVerificationInvalid
    );
}

#[actix_web::test]
async fn normalized_variants_of_an_owned_address_collide() {
    let state = common::setup().await;
    create_user(&state, "bob", "bob@example.test").await;
    let app = create_test_app!(state.clone());
    let req = actix_web::test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "bobclone",
            "email": "  BOB@EXAMPLE.test ",
            "password": "password1234"
        }))
        .to_request();
    let resp = actix_web::test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = actix_web::test::read_body_json(resp).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["code"], "auth.email_exists");
}

/// Reads the timestamps an email change to `address` stored: the link's issue and expiry, the
/// end of each cooldown it started (the account's, then the address's), and the account's
/// `updated_at`.
async fn stamped_times(state: &AppState, user_id: i64, address: &str) -> StampedTimes {
    let stores = &state.forge_stores;
    let tokens = stores
        .verification_tokens
        .list(&local::CONTACT_CHANGE)
        .await
        .unwrap();
    let [token] = tokens.as_slice() else {
        panic!("one link is stored, found {}", tokens.len());
    };
    let address = NormalizedEmail::parse(address).unwrap();
    let mut cooldowns_end_at = Vec::new();
    for subject in [
        CooldownSubject::Subject(&token.subject),
        CooldownSubject::Address(&address),
    ] {
        cooldowns_end_at.push(
            stores
                .verification_cooldowns
                .find(&local::CONTACT_CHANGE, subject)
                .await
                .unwrap()
                .expect("the email change started this cooldown"),
        );
    }
    StampedTimes {
        link_issued_at: token.issued_at,
        link_expires_at: token.expires_at,
        cooldowns_end_at,
        account_updated_at: user_repo::find_by_id(state.writer_db(), user_id)
            .await
            .unwrap()
            .updated_at,
    }
}

#[derive(Debug, PartialEq, Eq)]
struct StampedTimes {
    link_issued_at: DateTime<Utc>,
    link_expires_at: DateTime<Utc>,
    cooldowns_end_at: Vec<DateTime<Utc>>,
    account_updated_at: DateTime<Utc>,
}

/// An email change that waited for the account lock stamps everything with the time it got the
/// lock: the link's issue and expiry, both cooldowns (account and address) and the account's
/// `updated_at`. Another transaction holds the account row while the clock moves on by an hour.
/// `PostgreSQL` and `MySQL` only: `SQLite` write transactions take the database lock before
/// their first read, so the order is structural there.
#[actix_web::test]
async fn an_email_change_is_stamped_with_the_time_it_got_the_account_lock() {
    let (base, peer, _guard) = common::setup_instance_pair().await;
    if base.writer_db().get_database_backend() == sea_orm::DatabaseBackend::Sqlite {
        return;
    }
    let (state, clock) = common::auth::with_manual_clock(&base).await;
    let alice = create_user(&state, "alice", "alice@example.test").await;
    let policy =
        RuntimeContactVerificationPolicy::from_runtime_config(state.runtime_config()).unwrap();

    let held_for = TimeDelta::hours(1);
    let acquired = state
        .clock
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .unwrap()
        + held_for;
    let outcome = common::auth::while_account_row_held(
        &state,
        &peer,
        alice,
        local::request_email_change(&state, alice, "new@example.test"),
        async |_holder| clock.advance(held_for),
    )
    .await;
    assert!(matches!(outcome.unwrap(), EmailChangeOutcome::Requested(_)));

    let cooldown_end = acquired + TimeDelta::seconds(i64::from(policy.resend_cooldown.as_secs()));
    assert_eq!(
        stamped_times(&state, alice, "new@example.test").await,
        StampedTimes {
            link_issued_at: acquired,
            link_expires_at: acquired
                + TimeDelta::seconds(i64::from(policy.contact_change_ttl.as_secs())),
            cooldowns_end_at: vec![cooldown_end, cooldown_end],
            account_updated_at: acquired,
        }
    );
}

/// A resend decides on the locked account row: when a newer change lands while the resend
/// waits for the account lock, the resend mails the newer pending address and leaves it
/// pending, never the address the account showed before the lock. `PostgreSQL` and `MySQL`
/// only: `SQLite` write transactions take the database lock before their first read.
#[actix_web::test]
async fn a_resend_that_waited_for_the_account_lock_uses_the_newer_pending_address() {
    use aster_yggdrasil_model::entities::user;
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

    let (base, peer, _guard) = common::setup_instance_pair().await;
    if base.writer_db().get_database_backend() == sea_orm::DatabaseBackend::Sqlite {
        return;
    }
    let (state, clock) = common::auth::with_manual_clock(&base).await;
    let alice = create_user(&state, "alice", "alice@example.test").await;
    request_change(&state, &clock, alice, "first@example.test")
        .await
        .expect("the first change mails a link");
    let sender = aster_forge_mail::memory_sender_ref(&state.mail_sender).unwrap();
    let before = sender.messages().len();

    let outcome = common::auth::while_account_row_held(
        &state,
        &peer,
        alice,
        local::resend_email_change(&state, alice),
        async |holder| {
            // A newer change commits while the resend waits for the account row.
            user::Entity::update_many()
                .col_expr(
                    user::Column::PendingEmail,
                    sea_orm::sea_query::Expr::value(Some("second@example.test".to_owned())),
                )
                .filter(user::Column::Id.eq(alice))
                .exec(&holder)
                .await
                .expect("the newer change writes the pending address");
        },
    )
    .await;
    let Some(EmailChangeOutcome::Requested(info)) = outcome.unwrap() else {
        panic!("the resend should be recorded");
    };
    assert_eq!(info.pending_email.as_deref(), Some("second@example.test"));
    assert_eq!(
        user_repo::find_by_id(state.writer_db(), alice)
            .await
            .unwrap()
            .pending_email
            .as_deref(),
        Some("second@example.test")
    );
    common::flush_mail_outbox(&state).await;
    let sent = sender.messages();
    let resent = sent.get(before..).unwrap_or_default();
    assert_eq!(resent.len(), 1, "the resend mails once");
    assert_eq!(resent[0].to.address, "second@example.test");
}
