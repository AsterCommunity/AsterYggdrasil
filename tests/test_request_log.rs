//! Integration tests for the unified request-result log over the real product app.
//!
//! Each `/api/*` request must produce exactly one `request finished` event with the matched
//! route template, status, duration and failure classification; nothing outside `/api/` emits
//! one. The raw path, query tokens and Authorization values never reach the log.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_http::Request;
use actix_http::body::MessageBody;
use actix_web::dev::{Service, ServiceResponse};
use actix_web::{Error, test};
use aster_forge_logging::Level;
use aster_forge_logging::test_support::{CapturedEvent, CapturedLogs};
use aster_yggdrasil::api::error_code::AsterErrorCode;

fn finished(logs: &CapturedLogs) -> Vec<CapturedEvent> {
    logs.events()
        .into_iter()
        .filter(|event| event.message == "request finished")
        .collect()
}

async fn call<S, B>(logs: &CapturedLogs, app: &S, req: Request) -> u16
where
    S: Service<Request, Response = ServiceResponse<B>, Error = Error>,
    B: MessageBody,
{
    match logs.capture_future(test::try_call_service(app, req)).await {
        Ok(response) => {
            let status = response.status().as_u16();
            let _body = test::read_body(response).await;
            status
        }
        Err(error) => error.error_response().status().as_u16(),
    }
}

#[actix_web::test]
async fn a_public_api_request_emits_one_completion_event_without_leaking_the_query() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let logs = CapturedLogs::new();
    let req = common::request::get()
        .uri("/api/v1/auth/check?token=canary-query-token")
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 200);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.level, Level::Debug);
    assert_eq!(event.field("method"), Some("GET"));
    assert_eq!(event.field("route"), Some("/api/v1/auth/check"));
    assert_eq!(event.field("status"), Some("200"));
    assert!(event.field("duration_ms").is_some());
    assert!(event.field("request_id").is_some());
    assert_eq!(event.field("user_id"), None);
    assert_eq!(event.field("error_code"), None);
    assert!(!logs.text().contains("canary"), "{}", logs.text());
}

#[actix_web::test]
async fn an_authenticated_route_reports_the_user_id_and_route_template() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (access_token, _refresh) = register_and_login!(app);

    let logs = CapturedLogs::new();
    let req = common::request::get()
        .uri("/api/v1/me/overview")
        .insert_header(common::bearer_header(&access_token))
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 200);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("method"), Some("GET"));
    assert_eq!(event.field("route"), Some("/api/v1/me/overview"));
    assert_eq!(event.field("status"), Some("200"));
    assert_eq!(event.field("user_id"), Some("1"));
    assert_eq!(event.field("error_code"), None);
    assert!(!logs.text().contains(&access_token));
    let span = event
        .spans
        .iter()
        .find(|span| span.name == "request")
        .expect("the event lives inside the request span");
    assert!(
        span.fields
            .iter()
            .any(|(field, value)| *field == "account_id" && value == "1")
    );
}

#[actix_web::test]
async fn an_unauthenticated_protected_route_reports_its_api_error_code() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let logs = CapturedLogs::new();
    let req = common::request::get()
        .uri("/api/v1/admin/config")
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 401);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("route"), Some("/api/v1/admin/config"));
    assert_eq!(event.field("status"), Some("401"));
    assert_eq!(event.field("error_code"), Some("auth.token_invalid"));
    assert_eq!(event.field("user_id"), None);
}

#[actix_web::test]
async fn an_unmatched_api_path_reports_endpoint_not_found_and_keeps_the_raw_path_out() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let logs = CapturedLogs::new();
    let req = common::request::get()
        .uri("/api/v1/definitely-missing/canary-path-value")
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 404);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("route"), Some("unmatched"));
    assert_eq!(event.field("status"), Some("404"));
    assert_eq!(event.field("error_code"), Some("endpoint.not_found"));
    assert!(
        !logs.text().contains("canary-path-value"),
        "{}",
        logs.text()
    );
}

#[actix_web::test]
async fn a_yggdrasil_protocol_request_emits_one_completion_event_with_protocol_error_names() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let logs = CapturedLogs::new();
    let req = common::request::get().uri("/api/yggdrasil").to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 200);
    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("method"), Some("GET"));
    assert_eq!(event.field("route"), Some("/api/yggdrasil"));
    assert_eq!(event.field("status"), Some("200"));
    assert_eq!(event.field("error_code"), None);

    let logs = CapturedLogs::new();
    let req = common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({ "accessToken": "" }))
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 400);
    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(
        event.field("route"),
        Some("/api/yggdrasil/authserver/validate")
    );
    assert_eq!(event.field("status"), Some("400"));
    assert_eq!(event.field("error_code"), Some("IllegalArgumentException"));
}

#[actix_web::test]
async fn health_probes_emit_no_completion_event() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let logs = CapturedLogs::new();
    let req = common::request::get().uri("/health").to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 200);
    assert!(finished(&logs).is_empty(), "{}", logs.text());
}

#[actix_web::test]
async fn a_middleware_refusal_keeps_the_route_and_authenticated_user_id() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _refresh) = register_and_login!(app);
    let _plain_id = admin_create_user!(
        &app,
        admin_token,
        "plain_user",
        "plain@example.org",
        common::accounts::TEST_ACCOUNT_PASSWORD
    );
    let plain = login_user!(&app, "plain_user", common::accounts::TEST_ACCOUNT_PASSWORD);

    let logs = CapturedLogs::new();
    let req = common::request::get()
        .uri("/api/v1/admin/config")
        .insert_header(common::bearer_header(&plain))
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 403);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("route"), Some("/api/v1/admin/config"));
    assert_eq!(event.field("status"), Some("403"));
    assert_eq!(
        event.field("error_code"),
        Some(AsterErrorCode::AuthAdminRequired.as_str())
    );
    assert!(event.field("user_id").is_some());
    assert_ne!(event.field("user_id"), Some("1"));
}

#[actix_web::test]
async fn a_cors_preflight_on_an_api_path_emits_one_completion_event() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(&app);
    for (key, value) in [
        ("cors_enabled", serde_json::json!("true")),
        (
            "cors_allowed_origins",
            serde_json::json!(["https://panel.example.com"]),
        ),
    ] {
        let req = common::request::put()
            .uri(&format!("/api/v1/admin/config/{key}"))
            .insert_header(common::bearer_header(&admin_token))
            .set_json(serde_json::json!({ "value": value }))
            .to_request();
        let (status, body) = common::request::answer(&app, req).await;
        assert_eq!(status, 200, "config {key}: {body}");
    }

    let logs = CapturedLogs::new();
    let req = common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/api/v1/auth/check")
        .insert_header(("Origin", "https://panel.example.com"))
        .insert_header(("Access-Control-Request-Method", "GET"))
        .to_request();
    let status = call(&logs, &app, req).await;
    assert_eq!(status, 204);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("method"), Some("OPTIONS"));
    assert_eq!(event.field("route"), Some("/api/v1/auth/check"));
    assert_eq!(event.field("status"), Some("204"));
    assert_eq!(event.field("error_code"), None);
}
