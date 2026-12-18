//! "Confirm it's you" (`/auth/reverify`, AsterForge's `AccountStore::reverify`): an operation that
//! needs a recent sign-in answers `403 auth.recent_sign_in_required` once the session signed in
//! more than ten minutes ago; confirming with the password or one of the account's passkeys makes
//! the same session count as just signed in, and the operation goes through on a retry. No session
//! ends and no cookie is set. `/auth/me` shows the window; the password change needs none.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::http::{Method, header};
use actix_web::test;
use base64::Engine as _;
use chrono::TimeDelta;
use serde_json::{Value, json};
use webauthn_authenticator_rs::prelude::{Url, WebauthnAuthenticator};
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};
use webauthn_rs_proto::{AllowCredentials, ResidentKeyRequirement};

use aster_forge_auth::sessions::Actor;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::passkey_repo;
use aster_yggdrasil::services::auth::local;
use aster_yggdrasil::services::ops::audit::AuditRequestInfo;

use super::{Answer, PASSWORD, call, login, post, register, request, setup_site_on};

const REVERIFY: &str = "/api/v1/auth/reverify";
const PASSKEY_START: &str = "/api/v1/auth/reverify/passkey/start";
const PASSKEY_FINISH: &str = "/api/v1/auth/reverify/passkey/finish";
const PASSWORD_CHANGE: &str = "/api/v1/auth/password";
const EMAIL_CHANGE: &str = "/api/v1/auth/email/change";
const EMAIL_CHANGE_RESEND: &str = "/api/v1/auth/email/change/resend";
const PASSKEY_REGISTER_START: &str = "/api/v1/auth/passkeys/register/start";
const PASSKEY_REGISTER_FINISH: &str = "/api/v1/auth/passkeys/register/finish";
const RECENT: &str = "auth.recent_sign_in_required";
const NEW_PASSWORD: &str = "a-new-password-5678";

/// Forge's recent window (ten minutes), and a second.
fn past_the_recent_window() -> TimeDelta {
    TimeDelta::seconds(601)
}

/// Registers `username` and signs in: the session's access token.
async fn signed_in<S, B>(app: &S, username: &str, email: &str) -> String
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let registered = register(app, username, email).await;
    assert_eq!(registered.status, 200, "{}", registered.body);
    let signed_in = login(app, username, PASSWORD).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    signed_in.access.expect("the sign-in's access cookie")
}

/// `POST uri` as `access`, and whether the answer sets a cookie.
async fn post_seeing_cookies<S, B>(app: &S, uri: &str, access: &str, body: Value) -> (Answer, bool)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let resp = test::call_service(
        app,
        request(Method::POST, uri, Some(access))
            .set_json(body)
            .to_request(),
    )
    .await;
    let sets_cookie = resp.headers().contains_key(header::SET_COOKIE);
    let status = resp.status().as_u16();
    let bytes = test::read_body(resp).await;
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (
        Answer {
            status,
            body,
            access: None,
        },
        sets_cookie,
    )
}

async fn change_password<S, B>(app: &S, access: &str, current: &str, new: &str) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        request(Method::PUT, PASSWORD_CHANGE, Some(access))
            .set_json(json!({ "current_password": current, "new_password": new }))
            .to_request(),
    )
    .await
}

/// A manual clock starting at the current system time.
fn manual_clock() -> ManualClock {
    ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    )
}

/// Asking for a new address needs a recent sign-in: past the window it answers
/// `403 auth.recent_sign_in_required`; the password confirms the same session, which sets no
/// cookie, and the request goes through on a retry with the same token.

#[actix_web::test]
async fn the_password_confirms_a_stale_session_for_a_new_address() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let access = signed_in(&app, "stale_user", "stale@example.org").await;

    clock.advance(past_the_recent_window());
    let address = post(
        &app,
        EMAIL_CHANGE,
        Some(&access),
        json!({ "new_email": "fresh@example.org" }),
    )
    .await;
    assert_eq!(address.status, 403, "{}", address.body);
    assert_eq!(address.code(), RECENT);

    let (confirmed, sets_cookie) =
        post_seeing_cookies(&app, REVERIFY, &access, json!({ "password": PASSWORD })).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    assert_eq!(confirmed.code(), "success");
    assert!(!sets_cookie, "the session goes on as it is");

    let address = post(
        &app,
        EMAIL_CHANGE,
        Some(&access),
        json!({ "new_email": "fresh@example.org" }),
    )
    .await;
    assert_eq!(address.status, 200, "{}", address.body);
}

/// The password change needs no recent sign-in (AsterForge#861): past the window the current
/// password alone changes it, with no confirmation first.
#[actix_web::test]
async fn the_current_password_changes_the_password_of_a_stale_session() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let access = signed_in(&app, "old_session", "old@example.org").await;

    clock.advance(past_the_recent_window());
    let changed = change_password(&app, &access, PASSWORD, NEW_PASSWORD).await;
    assert_eq!(changed.status, 200, "{}", changed.body);
    let signed_in = login(&app, "old_session", NEW_PASSWORD).await;
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
}

/// `/auth/me` shows the session's recent window with the server's time: open right after the
/// sign-in, `null` once it passed, open again after a confirmation.
#[actix_web::test]
async fn me_shows_the_recent_window_with_the_servers_time() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let access = signed_in(&app, "window_user", "window@example.org").await;
    let me = async |access: &str| {
        let me = super::send(&app, Method::GET, "/api/v1/auth/me", Some(access)).await;
        assert_eq!(me.status, 200, "{}", me.body);
        assert_eq!(me.body["data"]["username"], "window_user");
        me.body["data"].clone()
    };
    let timestamp = |value: &Value| {
        chrono::DateTime::parse_from_rfc3339(value.as_str().expect("a timestamp"))
            .expect("an RFC 3339 timestamp")
    };

    let fresh = me(&access).await;
    let left = timestamp(&fresh["recent_until"]) - timestamp(&fresh["now"]);
    assert!(
        left > TimeDelta::zero() && left <= TimeDelta::minutes(10),
        "{fresh}"
    );

    clock.advance(past_the_recent_window());
    let stale = me(&access).await;
    assert!(stale["recent_until"].is_null(), "{stale}");
    assert!(stale["now"].is_string(), "{stale}");

    let confirmed = post(
        &app,
        REVERIFY,
        Some(&access),
        json!({ "password": PASSWORD }),
    )
    .await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    let again = me(&access).await;
    assert!(
        timestamp(&again["recent_until"]) > timestamp(&again["now"]),
        "{again}"
    );
}

/// A resend is not gated on a recent sign-in: past the window it still mails, and a session
/// that ended answers `auth.sign_in_again` (not a confirmation) to a resend.
#[actix_web::test]
async fn a_resend_needs_no_recent_sign_in_and_an_ended_session_signs_in_again() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let access = signed_in(&app, "resend_user", "resend@example.org").await;
    let requested = post(
        &app,
        EMAIL_CHANGE,
        Some(&access),
        json!({ "new_email": "later@example.org" }),
    )
    .await;
    assert_eq!(requested.status, 200, "{}", requested.body);

    clock.advance(past_the_recent_window());
    let resent = post(&app, EMAIL_CHANGE_RESEND, Some(&access), json!({})).await;
    assert_eq!(resent.status, 200, "{}", resent.body);

    let request = signed_in_request(&access);
    let user = local::current_user(&state, &request)
        .await
        .expect("the user is signed in");
    let proof = user.proof().expect("a full session");
    aster_yggdrasil::services::user::admin::revoke_user_sessions(
        &state,
        Actor::Offline,
        user.user().id(),
        &info(),
    )
    .await
    .expect("the user's sessions end");
    let origin = {
        use actix_web::HttpMessage as _;
        request
            .extensions()
            .get::<aster_forge_utils::url::RequestOrigin>()
            .cloned()
            .expect("the request's origin")
    };
    let refused = local::resend_email_change(&state, &proof, &origin, &info())
        .await
        .expect_err("an ended session resends nothing");
    assert_eq!(refused.api_error_code(), AsterErrorCode::AuthSignInAgain);
}

/// A wrong password is refused with the sign-in's answer and counts toward the sign-in's backoff:
/// from the third failure, even the right password waits (`429` with `Retry-After`). Rate limits
/// are on here (the backoff follows them), with an `auth` tier wide enough that only the backoff
/// refuses.
#[actix_web::test]
async fn a_wrong_password_is_refused_and_counts_toward_the_backoff() {
    let state = crate::common::setup_with_config(|config| {
        config.rate_limit = aster_yggdrasil::config::RateLimitConfig {
            enabled: true,
            auth: aster_forge_cache::GcraLimitConfig::new(
                std::num::NonZeroU64::new(1).expect("one second"),
                std::num::NonZeroU32::new(100).expect("a burst of 100"),
            )
            .expect("the tier is valid"),
            ..Default::default()
        };
        config.cache = crate::common::memory_cache_config();
    })
    .await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let access = signed_in(&app, "guess_user", "guess@example.org").await;

    for attempt in 1..=3 {
        let refused = post(
            &app,
            REVERIFY,
            Some(&access),
            json!({ "password": "not-the-password" }),
        )
        .await;
        assert_eq!(refused.status, 401, "attempt {attempt}: {}", refused.body);
        assert_eq!(refused.code(), "auth.credentials_failed");
    }
    let backing_off = test::call_service(
        &app,
        request(Method::POST, REVERIFY, Some(&access))
            .set_json(json!({ "password": PASSWORD }))
            .to_request(),
    )
    .await;
    assert_eq!(backing_off.status(), 429);
    assert!(backing_off.headers().contains_key(header::RETRY_AFTER));
    let body: Value = test::read_body_json(backing_off).await;
    assert_eq!(body["code"], AsterErrorCode::RateLimited.as_str());
}

/// A session that ends between its authentication and the confirmation's lock is not confirmed:
/// `401 auth.sign_in_again`, and the client signs in.
#[actix_web::test]
async fn a_session_that_ended_is_not_confirmed() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let access = signed_in(&app, "ended_user", "ended@example.org").await;
    let request = signed_in_request(&access);
    let user = local::current_user(&state, &request)
        .await
        .expect("the user is signed in");

    aster_yggdrasil::services::user::admin::revoke_user_sessions(
        &state,
        Actor::Offline,
        user.user().id(),
        &info(),
    )
    .await
    .expect("the user's sessions end");

    let refused = local::reverify_with_password(&state, &user, PASSWORD, &request)
        .await
        .expect_err("an ended session is not confirmed");
    assert_eq!(refused.api_error_code(), AsterErrorCode::AuthSignInAgain);
    let over_http = post(
        &app,
        REVERIFY,
        Some(&access),
        json!({ "password": PASSWORD }),
    )
    .await;
    assert_eq!(over_http.status, 401, "{}", over_http.body);
}

/// The confirmation leaves the account's other sessions alone.
#[actix_web::test]
async fn a_confirmation_ends_no_other_session() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state);
    setup_admin!(app);
    let access = signed_in(&app, "two_devices", "two@example.org").await;
    let other = login(&app, "two_devices", PASSWORD)
        .await
        .access
        .expect("a second session");

    clock.advance(past_the_recent_window());
    let confirmed = post(
        &app,
        REVERIFY,
        Some(&access),
        json!({ "password": PASSWORD }),
    )
    .await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);

    for token in [&access, &other] {
        let me = super::send(&app, Method::GET, "/api/v1/auth/me", Some(token)).await;
        assert_eq!(me.status, 200, "{}", me.body);
    }
}

/// Adding a passkey needs a recent sign-in; one of the account's passkeys confirms the session,
/// and another account's passkey does not.
#[actix_web::test]
async fn a_passkey_of_the_account_confirms_and_another_accounts_does_not() {
    let clock = manual_clock();
    let (state, _mailbox) = setup_site_on(&clock).await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);
    let access = signed_in(&app, "key_owner", "owner@example.org").await;
    let other = signed_in(&app, "key_other", "other@example.org").await;
    let (mut own_key, own_id) = register_passkey(&app, &access, "Laptop").await;
    let (mut other_key, other_id) = register_passkey(&app, &other, "Phone").await;

    clock.advance(past_the_recent_window());
    let (flow_id, challenge) = start_passkey_registration(&app, &access, "Tablet").await;
    let mut tablet = SoftPasskey::new(true);
    let credential = tablet
        .do_registration(origin(), challenge)
        .expect("the soft passkey registers");
    let added = post(
        &app,
        PASSKEY_REGISTER_FINISH,
        Some(&access),
        json!({ "flow_id": flow_id, "credential": credential }),
    )
    .await;
    assert_eq!(added.status, 403, "{}", added.body);
    assert_eq!(added.code(), RECENT);

    let foreign = assert_with(&app, &state, &access, &mut other_key, other_id).await;
    assert_eq!(foreign.status, 401, "{}", foreign.body);
    assert_eq!(foreign.code(), "auth.credentials_failed");

    let confirmed = assert_with(&app, &state, &access, &mut own_key, own_id).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);

    let (flow_id, challenge) = start_passkey_registration(&app, &access, "Tablet").await;
    let credential = tablet
        .do_registration(origin(), challenge)
        .expect("the soft passkey registers");
    let added = post(
        &app,
        PASSKEY_REGISTER_FINISH,
        Some(&access),
        json!({ "flow_id": flow_id, "credential": credential }),
    )
    .await;
    assert_eq!(added.status, 200, "{}", added.body);
}

/// The test app's origin, the passkeys' relying party.
fn origin() -> Url {
    Url::parse(crate::common::BROWSER_ORIGIN).expect("the test origin parses")
}

/// Starts a passkey registration as `access`: the flow id and the challenge, with the resident
/// key requirement relaxed for the soft passkey.
async fn start_passkey_registration<S, B>(
    app: &S,
    access: &str,
    name: &str,
) -> (String, CreationChallengeResponse)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let started = post(
        app,
        PASSKEY_REGISTER_START,
        Some(access),
        json!({ "name": name }),
    )
    .await;
    assert_eq!(started.status, 200, "{}", started.body);
    let flow_id = started.body["data"]["flow_id"]
        .as_str()
        .expect("a flow id")
        .to_owned();
    let mut challenge: CreationChallengeResponse =
        serde_json::from_value(started.body["data"]["public_key"].clone())
            .expect("the registration challenge parses");
    let selection = challenge
        .public_key
        .authenticator_selection
        .as_mut()
        .expect("an authenticator selection");
    selection.resident_key = Some(ResidentKeyRequirement::Discouraged);
    selection.require_resident_key = false;
    (flow_id, challenge)
}

/// Registers a soft passkey named `name` for `access`'s account (its sign-in is recent): the
/// authenticator and the passkey's row id.
async fn register_passkey<S, B>(app: &S, access: &str, name: &str) -> (SoftPasskey, i64)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let (flow_id, challenge) = start_passkey_registration(app, access, name).await;
    let mut key = SoftPasskey::new(true);
    let credential = key
        .do_registration(origin(), challenge)
        .expect("the soft passkey registers");
    let added = post(
        app,
        PASSKEY_REGISTER_FINISH,
        Some(access),
        json!({ "flow_id": flow_id, "credential": credential }),
    )
    .await;
    assert_eq!(added.status, 200, "{}", added.body);
    let id = added.body["data"]["id"].as_i64().expect("a passkey id");
    (key, id)
}

/// Confirms `access`'s session with `key` (the passkey row `passkey_id`, of whichever account):
/// the reverify ceremony over HTTP.
async fn assert_with<S, B>(
    app: &S,
    state: &aster_yggdrasil::runtime::AppState,
    access: &str,
    key: &mut SoftPasskey,
    passkey_id: i64,
) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let started = post(app, PASSKEY_START, Some(access), json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let flow_id = started.body["data"]["flow_id"]
        .as_str()
        .expect("a flow id")
        .to_owned();
    let mut challenge: RequestChallengeResponse =
        serde_json::from_value(started.body["data"]["public_key"].clone())
            .expect("the assertion challenge parses");
    let stored = passkey_repo::find_by_id(state.writer_db(), passkey_id)
        .await
        .expect("the passkey reads")
        .expect("the passkey exists");
    // The soft passkey keeps no resident key: name its credential, as a browser's would.
    challenge.public_key.allow_credentials = vec![AllowCredentials {
        type_: "public-key".to_owned(),
        id: base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(stored.credential_id.as_bytes())
            .expect("the credential id decodes"),
        transports: None,
    }];
    let user_handle = uuid::Uuid::parse_str(&stored.user_handle).expect("the user handle parses");
    let mut credential = key
        .do_authentication(origin(), challenge)
        .expect("the soft passkey asserts");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    post(
        app,
        PASSKEY_FINISH,
        Some(access),
        json!({ "flow_id": flow_id, "credential": credential }),
    )
    .await
}

fn info() -> AuditRequestInfo {
    AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    }
}

/// A request carrying `access`, as Forge's client-address middleware leaves it, for the service
/// calls that judge a session after it was authenticated.
fn signed_in_request(access: &str) -> actix_web::HttpRequest {
    use actix_web::HttpMessage as _;
    use aster_forge_utils::net::{OriginFields, Scheme, TrustedProxies};

    let request = actix_web::test::TestRequest::default()
        .insert_header(crate::common::bearer_header(access))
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
            host: Some("localhost:8080"),
            forwarded_proto: None,
            forwarded_host: None,
        },
    ));
    request
}
