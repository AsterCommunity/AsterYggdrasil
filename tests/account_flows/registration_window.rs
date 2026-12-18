//! The registration window (`auth_register_activation_ttl_secs`, AsterForge #702): a registration
//! awaiting activation lives only as long as the window it was made under, whatever its links.
//! Forge's own default window is a day, so a window shorter than that shows only if the product
//! hands its setting to the flows.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use chrono::TimeDelta;
use serde_json::json;

use super::{mailed_link, post, register, set_config};

const ACTIVATE: &str = "/api/v1/auth/register/activate";
const RESEND: &str = "/api/v1/auth/register/resend";
const LINK: &str = "/app/activate#token=";

/// The links mailed to `address` once `expected` of them arrived, or after two seconds: the
/// worker delivers a resend after the answer, so a count right after it could miss one.
async fn links_to(
    state: &aster_yggdrasil::runtime::AppState,
    mailbox: &aster_forge_mail::testing::MemoryMailSender,
    address: &str,
    expected: usize,
) -> usize {
    let mut mailed = 0;
    for _ in 0..100 {
        crate::common::flush_mail_outbox(state).await;
        mailed = mailbox
            .messages()
            .iter()
            .filter(|message| message.to.address == address)
            .filter(|message| {
                crate::common::extract_token_from_mail_message(message, LINK).is_some()
            })
            .count();
        if mailed >= expected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    mailed
}

/// With the shortest window (10 minutes), a registration 11 minutes old has expired: asking for
/// its link again mails nothing, and its first link activates nothing. Under Forge's default day
/// the same resend would mail a fresh link that activates the account.
#[actix_web::test]
async fn a_registration_past_its_window_gets_no_new_link_and_stays_inactive() {
    let clock = aster_forge_utils::time::ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let (state, mailbox) = super::setup_site_on(&clock).await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;
    set_config(
        &app,
        &admin,
        "auth_register_activation_ttl_secs",
        json!("600"),
    )
    .await;

    let registered = register(&app, "late_user", "late@example.org").await;
    assert_eq!(registered.status, 200, "{}", registered.body);
    assert_eq!(registered.body["data"]["requires_activation"], true);
    let first = mailed_link(&state, &mailbox, "late@example.org", LINK).await;
    assert_eq!(links_to(&state, &mailbox, "late@example.org", 1).await, 1);

    clock.advance(TimeDelta::seconds(660));
    let resent = post(
        &app,
        RESEND,
        None,
        json!({ "identifier": "late@example.org" }),
    )
    .await;
    assert_eq!(
        resent.status, 200,
        "the answer never tells: {}",
        resent.body
    );
    assert_eq!(
        links_to(&state, &mailbox, "late@example.org", 2).await,
        1,
        "an expired registration gets no new link"
    );

    let activated = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": first, "password": super::PASSWORD }),
    )
    .await;
    assert_eq!(activated.status, 400, "{}", activated.body);
    assert_eq!(activated.code(), "auth.link_not_valid");
    assert!(activated.access.is_none(), "no session");
}

/// Within its window the same registration gets its link again and activates: the refusal above
/// is the window's, not the resend's.
#[actix_web::test]
async fn a_registration_inside_its_window_gets_a_new_link_and_activates() {
    let clock = aster_forge_utils::time::ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let (state, mailbox) = super::setup_site_on(&clock).await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;
    set_config(
        &app,
        &admin,
        "auth_register_activation_ttl_secs",
        json!("600"),
    )
    .await;

    register(&app, "early_user", "early@example.org").await;
    mailed_link(&state, &mailbox, "early@example.org", LINK).await;

    clock.advance(TimeDelta::seconds(300));
    let resent = post(
        &app,
        RESEND,
        None,
        json!({ "identifier": "early@example.org" }),
    )
    .await;
    assert_eq!(resent.status, 200, "{}", resent.body);
    assert_eq!(links_to(&state, &mailbox, "early@example.org", 2).await, 2);
    let second = mailed_link(&state, &mailbox, "early@example.org", LINK).await;

    let activated = post(
        &app,
        ACTIVATE,
        None,
        json!({ "token": second, "password": super::PASSWORD }),
    )
    .await;
    assert_eq!(activated.status, 200, "{}", activated.body);
    assert!(activated.access.is_some(), "the activation signs in");
}
