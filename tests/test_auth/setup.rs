//! Setup, public site URL and captcha flows of the auth surface.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn auth_setup_login_me_and_logout_flow() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/check")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["initialized"], false);

    let access_token = setup_admin!(app);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/check")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(status, 200, "auth check failed with body: {body}");
    assert_eq!(body["data"]["initialized"], true);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&access_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["username"], "admin");
    assert_eq!(body["data"]["role"], "admin");
}

#[actix_web::test]
async fn auth_setup_saves_public_site_url_to_runtime_config() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/setup")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin",
            "email": "admin@example.com",
            "password": "password1234",
            "public_site_url": "https://Skin.EXAMPLE.test/"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let stored = state
        .system_config()
        .find(aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key())
        .await
        .unwrap()
        .expect("public_site_url config should be stored");
    assert_eq!(stored.value, r#"["https://skin.example.test"]"#);
    // Setup saves the site URL before the first account exists, so no account wrote it.
    assert_eq!(stored.updated_by, None);
    assert_eq!(
        aster_yggdrasil::config::site_url::public_site_urls(&state.runtime_config),
        vec!["https://skin.example.test".to_string()]
    );
}

#[actix_web::test]
async fn register_skips_activation_when_activation_is_disabled() {
    let (state, mailbox) = common::setup_with_mailbox().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "false",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "direct-user",
            "email": "Direct@Example.COM",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert!(
        common::extract_cookie(&resp, "ygg-access").is_some(),
        "non-activation registration should issue session cookies"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], false);
    let user = common::accounts::account_by_identifier(&state, "direct@example.com")
        .await
        .expect("registered user should exist");
    assert_eq!(user.email(), "direct@example.com");
    assert!(!user.awaiting_activation());

    common::flush_mail_outbox(&state).await;
    assert!(mailbox.messages().is_empty());
}

#[actix_web::test]
async fn auth_captcha_policy_and_challenge_are_public() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/captcha/policy")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["enabled"], true);
    assert_eq!(body["data"]["login_required"], true);
    assert_eq!(body["data"]["register_required"], true);
    assert_eq!(body["data"]["invitation_accept_required"], true);
    assert_eq!(body["data"]["register_activation_resend_required"], true);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(
        body["data"]["challenge_id"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
    assert_eq!(body["data"]["mime"], "image/jpeg");
    assert_eq!(body["data"]["expires_in"], 120);
    assert!(
        body["data"]["image_base64"]
            .as_str()
            .is_some_and(|value| value.starts_with("data:image/jpeg;base64,"))
    );
}

#[actix_web::test]
async fn auth_captcha_blocks_password_flows_when_required() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaRequired.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present");

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234",
            "captcha_challenge_id": challenge_id,
            "captcha_answer": "definitely-wrong"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaInvalid.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "captcha-user",
            "email": "captcha@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaRequired.as_str());
}

/// One challenge carries one atomic attempt budget: `auth_captcha_max_attempts`
/// (default 3) wrong answers answer invalid, the budget's last slot kills the
/// challenge, and any later answer on it answers expired. Racing wrong answers
/// cannot overdraw the budget — the acquire is atomic per cache backend, which
/// is the mutation check for review 2026-12-20 m4: reverting to the
/// read-modify-write counter over the cached entry lets concurrent answers
/// undercount, and the concurrent half of this test then fails its counts.
#[actix_web::test]
async fn captcha_attempt_budget_is_enforced_atomically() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let wrong_answer_login = |challenge_id: &str, peer: &str| {
        crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr(peer.parse().expect("peer address parses"))
            .set_json(serde_json::json!({
                "identifier": "admin",
                "password": "password1234",
                "captcha_challenge_id": challenge_id,
                "captcha_answer": "definitely-wrong"
            }))
            .to_request()
    };

    // Sequentially: exactly `max_attempts` wrong answers spend the budget,
    // and the next answer on the same challenge answers expired.
    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present")
        .to_string();
    for _ in 0..3 {
        let resp =
            test::call_service(&app, wrong_answer_login(&challenge_id, "127.0.0.1:10001")).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], AsterErrorCode::AuthCaptchaInvalid.as_str());
    }
    let resp = test::call_service(&app, wrong_answer_login(&challenge_id, "127.0.0.1:10001")).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaExpired.as_str());

    // Concurrently: eight racing wrong answers against a budget of three
    // admit exactly three — the rest find the challenge already gone. Each
    // request carries its own peer address so the per-IP tier cannot refuse
    // any of them before the captcha is judged.
    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present")
        .to_string();
    let requests =
        (0..8).map(|index| wrong_answer_login(&challenge_id, &format!("127.0.0.1:2{index:04}")));
    let responses = futures::future::join_all(
        requests
            .map(|request| test::call_service(&app, request))
            .collect::<Vec<_>>(),
    )
    .await;
    let mut invalid = 0_u32;
    let mut expired = 0_u32;
    for response in responses {
        let body: Value = test::read_body_json(response).await;
        match body["code"].as_str() {
            Some(code) if code == AsterErrorCode::AuthCaptchaInvalid.as_str() => {
                invalid = invalid.saturating_add(1);
            }
            Some(code) if code == AsterErrorCode::AuthCaptchaExpired.as_str() => {
                expired = expired.saturating_add(1);
            }
            other => panic!("unexpected captcha answer code: {other:?}"),
        }
    }
    assert_eq!(invalid, 3, "the budget admits exactly three wrong answers");
    assert_eq!(expired, 5, "the rest find the challenge gone");
}

/// A request whose acquire lands after the budget is spent but before the
/// challenge is gone — the racing window the concurrent test cannot hit
/// deterministically — must answer expired, not invalid: it was granted no
/// budget, so it never earned the invalid answer (local CodeRabbit round,
/// 2026-12-21). The bucket is drained directly, which is exactly what the
/// racing answers produce.
#[actix_web::test]
async fn captcha_budget_spent_while_challenge_is_cached_answers_expired() {
    use aster_forge_cache::{GcraFallback, GcraLimit};
    use std::num::NonZeroU32;
    use std::time::Duration;

    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present")
        .to_string();

    // Drain the challenge's bucket directly: the default policy grants three
    // attempts per 120-second period. The key is the kernel's namespace plus
    // its `:attempts:` segment and the challenge id; this pins that layout to
    // the wire behavior.
    let bucket_key = format!(
        "{}:attempts:{challenge_id}",
        aster_yggdrasil::services::auth::captcha::CAPTCHA_NAMESPACE
    );
    let limit = GcraLimit::new(Duration::from_secs(120), NonZeroU32::new(3).unwrap())
        .expect("the budget limit should be valid");
    for _ in 0..3 {
        let outcome = state
            .rate_limiter()
            .acquire(&bucket_key, limit, GcraFallback::Local)
            .await
            .expect("the bucket acquire should decide");
        assert!(
            matches!(
                outcome.decision(),
                aster_forge_cache::GcraDecision::Allowed { .. }
            ),
            "the first three acquires should be admitted"
        );
    }

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:10002".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234",
            "captcha_challenge_id": challenge_id,
            "captcha_answer": "definitely-wrong"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaExpired.as_str());
}

#[actix_web::test]
async fn captcha_challenge_pins_its_budget_period_at_issuance() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present");

    // The cached challenge carries the issuance-time refill period (the
    // default `auth_captcha_ttl_secs` is 120), so a later policy TTL change
    // cannot re-arm this challenge's budget. The key is the kernel's
    // namespace plus its `:challenge:` segment and the id.
    use aster_forge_cache::CacheExt as _;
    let cached: Option<serde_json::Value> = state
        .cache()
        .get(&format!(
            "{}:challenge:{challenge_id}",
            aster_yggdrasil::services::auth::captcha::CAPTCHA_NAMESPACE
        ))
        .await;
    assert_eq!(
        cached.expect("the challenge should be cached")["budget_period_secs"],
        120
    );
}

/// A cached challenge whose expiry has passed answers expired and is
/// removed before any budget is spent.
#[actix_web::test]
async fn captcha_expired_cached_challenge_answers_expired() {
    use aster_forge_cache::CacheExt as _;

    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    // The kernel's record: a unix-seconds expiry. This one read before the
    // Unix-epoch issue the kernel's clock guard exists for.
    let expired_entry = serde_json::json!({
        "answer_hash": "1111111111111111111111111111111111111111111111111111111111111111",
        "budget_period_secs": 120,
        "expires_at": 946_684_800_i64
    });
    state
        .cache()
        .set(
            &format!(
                "{}:challenge:expired-challenge",
                aster_yggdrasil::services::auth::captcha::CAPTCHA_NAMESPACE
            ),
            &expired_entry,
            Some(120),
        )
        .await;

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:10005".parse().expect("peer address parses"))
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234",
            "captcha_challenge_id": "expired-challenge",
            "captcha_answer": "definitely-wrong"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaExpired.as_str());
}

/// A challenge cached by a pre-upgrade release (no `budget_period_secs`, the
/// old counter fields) is refused instead of restarting from a full budget:
/// the client fetches a fresh challenge (review round 2026-12-21, remote
/// CodeRabbit).
#[actix_web::test]
async fn captcha_legacy_challenge_without_budget_period_answers_expired() {
    use aster_forge_cache::CacheExt as _;

    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    // A pre-upgrade record (a DateTime expiry, the old counter fields, no
    // pinned period) does not parse as the kernel's record: it is refused as
    // expired and never restarts from a full budget. Entries under the old
    // `auth:captcha:` namespace are simply never read.
    let legacy = serde_json::json!({
        "answer_hash": "0000000000000000000000000000000000000000000000000000000000000000",
        "attempts": 1,
        "max_attempts": 3,
        "expires_at": "2100-01-01T00:00:00Z"
    });
    state
        .cache()
        .set(
            &format!(
                "{}:challenge:legacy-challenge",
                aster_yggdrasil::services::auth::captcha::CAPTCHA_NAMESPACE
            ),
            &legacy,
            Some(120),
        )
        .await;

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:10003".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234",
            "captcha_challenge_id": "legacy-challenge",
            "captcha_answer": "definitely-wrong"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaExpired.as_str());
}

/// Tightening the policy TTL after issuance must not re-arm an issued
/// challenge's GCRA budget: the refill period is pinned to the TTL at
/// issuance (remote CodeRabbit round, 2026-12-21). The manual clock crosses
/// the new period deterministically — no sleeps. Under the mutation (reading
/// the current TTL as the period) the tightened 10-second budget refills by
/// the time the clock advances 15 seconds, the third wrong answer stops
/// spending the last slot, and the final expired assertion fails.
#[actix_web::test]
async fn captcha_budget_period_survives_a_policy_ttl_tightening() {
    let (state, manual) = common::setup_with_manual_clock().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
        "true",
    );
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let wrong_answer_login = |challenge_id: &str| {
        crate::common::request::post()
            .uri("/api/v1/auth/login")
            .peer_addr("127.0.0.1:10004".parse().expect("peer address parses"))
            .set_json(serde_json::json!({
                "identifier": "admin",
                "password": "password1234",
                "captcha_challenge_id": challenge_id,
                "captcha_answer": "definitely-wrong"
            }))
            .to_request()
    };

    let req = crate::common::request::post()
        .uri("/api/v1/auth/captcha")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let challenge_id = body["data"]["challenge_id"]
        .as_str()
        .expect("captcha challenge id should be present")
        .to_string();

    // Two wrong answers leave one attempt of the issuance-time budget.
    for _ in 0..2 {
        let resp = test::call_service(&app, wrong_answer_login(&challenge_id)).await;
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], AsterErrorCode::AuthCaptchaInvalid.as_str());
    }

    // Tighten the policy TTL, then move across the new 10-second refill
    // period — still inside the challenge's original 120-second expiry.
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_TTL_SECS.key(),
        "10",
    );
    let now = state
        .clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the manual clock should read");
    let later = now
        .checked_add_signed(chrono::TimeDelta::seconds(15))
        .expect("the advanced time should be representable");
    manual.set(later);

    // The pinned 120-second period granted no refill across those 15
    // seconds, so the third wrong answer spends the budget's last slot and
    // kills the challenge.
    let resp = test::call_service(&app, wrong_answer_login(&challenge_id)).await;
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaInvalid.as_str());
    let resp = test::call_service(&app, wrong_answer_login(&challenge_id)).await;
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCaptchaExpired.as_str());
}

#[actix_web::test]
async fn auth_captcha_disabled_keeps_password_flows_compatible() {
    let state = common::setup().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
        "false",
    );
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "no-captcha-user",
            "email": "no-captcha@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], false);
}

#[actix_web::test]
async fn auth_captcha_respects_password_flow_switches() {
    let state = common::setup().await;
    for (key, value) in [
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED.key(),
            "true",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_LOGIN_REQUIRED.key(),
            "false",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_REGISTER_REQUIRED.key(),
            "false",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED
                .key(),
            "false",
        ),
        (
            aster_yggdrasil::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED.key(),
            "true",
        ),
        // An activation link is mailed to a page of the public site.
        (
            aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
            r#"["http://localhost:8080"]"#,
        ),
    ] {
        crate::common::apply_setting(&state, key, value);
    }
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let login_token = login_user!(app, "admin", "password1234");
    assert!(!login_token.is_empty());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "switch-user",
            "email": "switch@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["requires_activation"], true);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/register/resend")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "switch@example.com"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn auth_setup_accepts_localhost_http_public_site_url() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/setup")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin",
            "email": "admin@example.com",
            "password": "password1234",
            "public_site_url": "http://localhost:3000"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let stored = state
        .system_config()
        .find(aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key())
        .await
        .unwrap()
        .expect("public_site_url config should be stored");
    assert_eq!(stored.value, r#"["http://localhost:3000"]"#);
}

#[actix_web::test]
async fn auth_setup_rejects_invalid_public_site_url_before_creating_user() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/setup")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin",
            "email": "admin@example.com",
            "password": "password1234",
            "public_site_url": "https://example.com/app"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::ConfigValidationFailed.as_str()
    );
    assert!(
        common::accounts::account_by_identifier(&state, "admin")
            .await
            .is_none(),
        "a refused setup creates no account"
    );
}
