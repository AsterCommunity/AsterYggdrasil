//! Redaction regression tests for log lines on paths carrying user data.

#[macro_use]
mod common;

use aster_forge_logging::test_support::CapturedLogs;
use aster_yggdrasil::services::mail::sender::send_test_email;
use aster_yggdrasil::services::ops::audit::AuditRequestInfo;
use aster_yggdrasil::services::yggdrasil::profiles_by_names;

#[actix_web::test]
async fn a_failed_login_never_logs_identifier_password_ip_or_user_agent() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = register_and_login!(app);

    let logs = CapturedLogs::new();
    let req = common::request::post()
        .uri("/api/v1/auth/login")
        .insert_header(("User-Agent", "canary-agent/1.0"))
        .set_json(serde_json::json!({
            "identifier": "test@example.com",
            "password": "canary-password-value"
        }))
        .to_request();
    let response = logs
        .capture_future(actix_web::test::try_call_service(&app, req))
        .await;
    let status = match response {
        Ok(response) => response.status().as_u16(),
        Err(error) => error.error_response().status().as_u16(),
    };
    assert_eq!(status, 401);
    let text = logs.text();
    assert!(!text.contains("test@example.com"), "{text}");
    assert!(!text.contains("canary-password-value"), "{text}");
    assert!(!text.contains("canary-agent/1.0"), "{text}");
    assert!(!text.contains("198.51.100.20"), "{text}");
}

#[actix_web::test]
async fn the_config_mail_action_never_logs_the_actor_username_or_target_email() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _refresh) = register_and_login!(app);

    let logs = CapturedLogs::new();
    let req = common::request::post()
        .uri("/api/v1/admin/config/mail/action")
        .peer_addr("127.0.0.1:12345".parse().expect("peer parses"))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({ "action": "send_test_email" }))
        .to_request();
    let response = logs
        .capture_future(actix_web::test::try_call_service(&app, req))
        .await;
    let status = match response {
        Ok(response) => response.status().as_u16(),
        Err(error) => error.error_response().status().as_u16(),
    };
    assert!(
        matches!(status, 200 | 503),
        "the request must reach the mail action branch, got {status}"
    );
    let text = logs.text();
    assert!(
        text.contains("config: executing mail action"),
        "the mail action branch must have run: {text}"
    );
    assert!(!text.contains("test@example.com"), "{text}");
    assert!(!text.contains("testuser"), "{text}");
}

#[actix_web::test]
async fn the_smtp_test_email_never_logs_the_recipient_or_actor() {
    let state = common::setup().await;
    let logs = CapturedLogs::new();
    let _outcome = logs
        .capture_future(send_test_email(
            &state,
            "canary-address@example.com",
            Some("canary-actor"),
        ))
        .await;
    let text = logs.text();
    assert!(!text.contains("canary-address"), "{text}");
    assert!(!text.contains("canary-actor"), "{text}");
}

#[actix_web::test]
async fn yggdrasil_has_joined_never_logs_the_player_name_or_server_id() {
    let state = common::setup().await;
    let logs = CapturedLogs::new();
    let result = logs
        .capture_future(
            aster_yggdrasil::services::yggdrasil::session_flow::has_joined(
                &state,
                "CanaryPlayer",
                "canary-server-id",
                None,
                AuditRequestInfo {
                    ip_address: None,
                    user_agent: None,
                },
            ),
        )
        .await;
    assert!(result.is_ok(), "{result:?}");
    let text = logs.text();
    assert!(!text.contains("CanaryPlayer"), "{text}");
    assert!(!text.contains("canary-server-id"), "{text}");
}

#[actix_web::test]
async fn yggdrasil_profile_name_lookup_never_logs_the_player_name() {
    let state = common::setup().await;
    let logs = CapturedLogs::new();
    let names = vec!["CanaryPlayer".to_string()];
    let result = logs.capture_future(profiles_by_names(&state, &names)).await;
    assert!(result.is_ok(), "{result:?}");
    let text = logs.text();
    assert!(!text.contains("CanaryPlayer"), "{text}");
}
