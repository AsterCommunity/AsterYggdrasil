//! Per-account login failure backoff on the web login and Yggdrasil
//! `authenticate`: engagement, enumeration safety, recovery, reset on success,
//! and its order relative to the captcha.

#[macro_use]
mod common;

use crate::common::clock::wall_now;
use std::num::{NonZeroU32, NonZeroU64};
use std::time::Duration;

use actix_web::http::StatusCode;
use actix_web::test;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::runtime::AppState;
use serde_json::{Value, json};

/// Rate limiting on (the backoff follows the static switch) with token
/// buckets wide enough that only the backoff can reject, and a memory cache.
async fn setup_with_backoff() -> AppState {
    let base = common::setup().await;
    let mut config = (*base.config).clone();
    let wide = aster_yggdrasil::config::RateLimitTier {
        seconds_per_request: NonZeroU64::new(1).unwrap(),
        burst_size: NonZeroU32::new(1_000).unwrap(),
    };
    config.rate_limit = aster_yggdrasil::config::RateLimitConfig {
        enabled: true,
        auth: wide.clone(),
        public: wide.clone(),
        api: wide.clone(),
        write: wide,
        ..Default::default()
    };
    let cache = aster_forge_cache::create_cache(
        &aster_forge_cache::CacheConfig {
            backend: "memory".to_string(),
            default_ttl: 60,
            ..Default::default()
        },
        aster_forge_cache::CacheBackendFailurePolicy::ReturnError,
        aster_forge_cache::CacheMetrics::disabled(),
    )
    .await
    .expect("test cache should build");
    let rate_limiter = common::memory_rate_limiter(
        cache.clone(),
        std::sync::Arc::new(aster_forge_utils::time::SystemClock),
    )
    .await;
    let state = common::rebuild_state(&base, |parts| {
        parts.config = std::sync::Arc::new(config);
        parts.cache = cache;
        parts.rate_limiter = rate_limiter;
        parts.mail_sender = aster_forge_mail::memory_sender();
        parts.metrics = aster_forge_metrics::NoopMetrics::arc();
    });
    let saved = state
        .forge_stores
        .system_config
        .upsert(aster_forge_config::SystemConfigUpsert {
            key: aster_yggdrasil::config::definitions::PUBLIC_SITE_URL_KEY,
            value: r#"["http://localhost"]"#,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .expect("public_site_url config should update");
    state.runtime_config().apply(saved);
    state
}

/// One web login attempt; returns the status, body code, and Retry-After.
async fn web_login<S, B>(
    app: &S,
    identifier: &str,
    password: &str,
) -> (StatusCode, String, Option<u64>)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(json!({ "identifier": identifier, "password": password }))
        .to_request();
    let resp = test::call_service(app, req).await;
    let status = resp.status();
    let retry_after = retry_after(resp.headers());
    let body: Value = test::read_body_json(resp).await;
    (
        status,
        body["code"].as_str().unwrap_or_default().to_string(),
        retry_after,
    )
}

/// One Yggdrasil authenticate attempt; returns the status, protocol error
/// name, and Retry-After.
async fn ygg_authenticate<S, B>(
    app: &S,
    username: &str,
    password: &str,
) -> (StatusCode, String, Option<u64>)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let req = test::TestRequest::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .set_json(json!({
            "username": username,
            "password": password,
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(app, req).await;
    let status = resp.status();
    let retry_after = retry_after(resp.headers());
    let body: Value = test::read_body_json(resp).await;
    (
        status,
        body["error"].as_str().unwrap_or_default().to_string(),
        retry_after,
    )
}

fn without_retry_after(
    transcript: &[(StatusCode, String, Option<u64>)],
) -> Vec<(StatusCode, &str)> {
    transcript
        .iter()
        .map(|(status, code, _)| (*status, code.as_str()))
        .collect()
}

fn retry_after(headers: &actix_web::http::header::HeaderMap) -> Option<u64> {
    headers
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}

/// Three failures start a 2 second backoff for both an existing and an
/// unknown identifier, with identical statuses, codes, and Retry-After.
#[actix_web::test]
async fn web_login_backoff_engages_identically_for_known_and_unknown_accounts() {
    let state = setup_with_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let mut transcripts = Vec::new();
    for identifier in ["admin", "nobody-here"] {
        let mut transcript = Vec::new();
        for _ in 0..3 {
            transcript.push(web_login(&app, identifier, "wrong-password").await);
        }
        // Even the right password is refused while backing off.
        transcript.push(web_login(&app, identifier, "password1234").await);
        transcripts.push(transcript);
    }
    for transcript in &transcripts {
        for attempt in &transcript[..3] {
            assert_eq!(attempt.0, StatusCode::UNAUTHORIZED, "{transcript:?}");
            assert_eq!(attempt.1, AsterErrorCode::AuthCredentialsFailed.as_str());
        }
        let blocked = &transcript[3];
        assert_eq!(blocked.0, StatusCode::TOO_MANY_REQUESTS, "{transcript:?}");
        assert_eq!(blocked.1, AsterErrorCode::RateLimited.as_str());
        assert!(matches!(blocked.2, Some(1..=2)), "{transcript:?}");
    }
    // Status and code must match exactly; Retry-After is range-checked above
    // because the two windows started at different instants.
    assert_eq!(
        without_retry_after(&transcripts[0]),
        without_retry_after(&transcripts[1]),
        "known and unknown identifiers must be indistinguishable"
    );
}

/// The backoff expires on its own, a success clears the failure count, and
/// a blocked attempt neither counts nor extends the block.
#[actix_web::test]
async fn web_login_backoff_expires_and_success_resets_the_count() {
    let state = setup_with_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    for _ in 0..3 {
        web_login(&app, "Admin", "wrong-password").await;
    }
    // Case and whitespace variants share the identifier's backoff.
    let blocked = web_login(&app, " admin ", "wrong-password").await;
    assert_eq!(blocked.0, StatusCode::TOO_MANY_REQUESTS);
    tokio::time::sleep(Duration::from_millis(2_100)).await;

    // Window over: the real owner gets in, which forgets every failure.
    let (status, ..) = web_login(&app, "admin", "password1234").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        StatusCode::UNAUTHORIZED,
        StatusCode::UNAUTHORIZED,
        StatusCode::UNAUTHORIZED,
        StatusCode::TOO_MANY_REQUESTS,
    ] {
        assert_eq!(web_login(&app, "admin", "wrong-password").await.0, expected);
    }
}

/// The captcha runs before the backoff: requests that fail the captcha are
/// rejected before any credential check and cannot push a real account into
/// backoff.
#[actix_web::test]
async fn web_login_captcha_failures_do_not_feed_the_backoff() {
    let state = setup_with_backoff().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    state.runtime_config.apply(common::system_config_model(
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED_KEY,
        "true",
    ));
    for _ in 0..5 {
        let (status, code, _) = web_login(&app, "admin", "wrong-password").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(code, AsterErrorCode::AuthCaptchaRequired.as_str());
    }
    state.runtime_config.apply(common::system_config_model(
        aster_yggdrasil::config::auth_runtime::AUTH_CAPTCHA_ENABLED_KEY,
        "false",
    ));
    let (status, ..) = web_login(&app, "admin", "password1234").await;
    assert_eq!(status, StatusCode::OK);
}

/// Yggdrasil `authenticate` shares the identifier's backoff, answers with the
/// protocol `TooManyRequestsException`, and treats unknown accounts the same.
#[actix_web::test]
async fn yggdrasil_authenticate_backoff_is_protocol_shaped_and_enumeration_safe() {
    let state = setup_with_backoff().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let mut transcripts = Vec::new();
    for username in ["admin@example.com", "ghost@example.com"] {
        let mut transcript = Vec::new();
        for _ in 0..3 {
            transcript.push(ygg_authenticate(&app, username, "wrong-password").await);
        }
        transcript.push(ygg_authenticate(&app, username, "password1234").await);
        // The web login sees the same identifier's backoff: spraying cannot
        // switch endpoints to double its budget. Checked right away, while
        // the 2s window is certainly still open.
        let (status, ..) = web_login(&app, username, "password1234").await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{username}");
        transcripts.push(transcript);
    }
    for transcript in &transcripts {
        for attempt in &transcript[..3] {
            assert_eq!(attempt.0, StatusCode::FORBIDDEN, "{transcript:?}");
            assert_eq!(attempt.1, "ForbiddenOperationException");
        }
        let blocked = &transcript[3];
        assert_eq!(blocked.0, StatusCode::TOO_MANY_REQUESTS, "{transcript:?}");
        assert_eq!(blocked.1, "TooManyRequestsException");
        assert!(matches!(blocked.2, Some(1..=2)), "{transcript:?}");
    }
    assert_eq!(
        without_retry_after(&transcripts[0]),
        without_retry_after(&transcripts[1])
    );

    tokio::time::sleep(Duration::from_millis(2_100)).await;
    let (status, ..) = ygg_authenticate(&app, "admin@example.com", "password1234").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        ygg_authenticate(&app, "admin@example.com", "wrong-password")
            .await
            .0,
        StatusCode::FORBIDDEN,
        "a success must reset the failure count"
    );
}

/// With rate limiting switched off (as in the default test config), the
/// backoff never engages.
#[actix_web::test]
async fn backoff_follows_the_rate_limit_switch() {
    let state = common::setup_with_memory_cache().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    for _ in 0..5 {
        assert_eq!(
            web_login(&app, "admin", "wrong-password").await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        web_login(&app, "admin", "password1234").await.0,
        StatusCode::OK
    );
}

/// Account state is revealed only to callers who know the password: a
/// disabled account answers a wrong password exactly like an unknown
/// identifier, and only the right password yields `user_disabled`.
#[actix_web::test]
async fn web_login_hides_disabled_accounts_behind_the_password_check() {
    let state = common::setup().await;
    let password_hash =
        aster_yggdrasil::services::auth::local::hash_password_with_runtime(&state, "password1234")
            .await
            .unwrap();
    aster_yggdrasil::db::repository::user_repo::create_with_options(
        state.writer_db(),
        wall_now(),
        "disabled-player",
        "disabled-player@example.com",
        password_hash.as_str(),
        aster_yggdrasil_model::types::user::UserRole::User,
        aster_yggdrasil_model::types::user::UserStatus::Disabled,
        false,
    )
    .await
    .unwrap();
    let app = create_test_app!(state);

    let disabled = web_login(&app, "disabled-player", "wrong-password").await;
    let unknown = web_login(&app, "nobody-at-all", "wrong-password").await;
    assert_eq!((disabled.0, &disabled.1), (unknown.0, &unknown.1));
    assert_eq!(disabled.0, StatusCode::UNAUTHORIZED);

    let (status, code, _) = web_login(&app, "disabled-player", "password1234").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(code, AsterErrorCode::AuthUserDisabled.as_str());
}

/// A correct password never feeds the backoff, even when account policy then
/// rejects the login, and it clears earlier failures: a disabled owner keeps
/// getting the policy rejection instead of drifting into 429.
#[actix_web::test]
async fn correct_password_policy_rejections_do_not_feed_the_backoff() {
    let state = setup_with_backoff().await;
    let password_hash =
        aster_yggdrasil::services::auth::local::hash_password_with_runtime(&state, "password1234")
            .await
            .unwrap();
    aster_yggdrasil::db::repository::user_repo::create_with_options(
        state.writer_db(),
        wall_now(),
        "disabled-launcher",
        "disabled-launcher@example.com",
        password_hash.as_str(),
        aster_yggdrasil_model::types::user::UserRole::User,
        aster_yggdrasil_model::types::user::UserStatus::Disabled,
        false,
    )
    .await
    .unwrap();
    let app = create_test_app!(state);
    let username = "disabled-launcher@example.com";

    // Two guesses, then the owner retries with the right password: the
    // failures are cleared, so two more guesses still stay below the
    // threshold.
    for _ in 0..2 {
        assert_eq!(
            ygg_authenticate(&app, username, "wrong-password").await.0,
            StatusCode::FORBIDDEN
        );
    }
    for _ in 0..4 {
        let (status, error, _) = ygg_authenticate(&app, username, "password1234").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(error, "ForbiddenOperationException");
    }
    for _ in 0..2 {
        assert_eq!(
            ygg_authenticate(&app, username, "wrong-password").await.0,
            StatusCode::FORBIDDEN
        );
    }
    // Web login: same rule, the policy rejection repeats without backoff.
    for _ in 0..4 {
        let (status, code, _) = web_login(&app, username, "password1234").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(code, AsterErrorCode::AuthUserDisabled.as_str());
    }
}
