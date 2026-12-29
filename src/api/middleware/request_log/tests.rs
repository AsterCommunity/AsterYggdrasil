#![expect(
    clippy::indexing_slicing,
    reason = "test code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes"
)]

use super::{RequestResultLog, mark_error_code};
use crate::api::error_code::AsterErrorCode;
use crate::errors::AsterError;
use crate::services::auth::local::AuthUserInfo;
use crate::services::user::account::UserEmailStanding;
use crate::services::user::profile::{AvatarInfo, UserProfileInfo};
use actix_web::{
    App, Error, HttpMessage, HttpResponse,
    dev::{Service, ServiceRequest, ServiceResponse, Transform as _},
    http::header,
    test as actix_test, web,
};
use aster_forge_logging::Level;
use aster_forge_logging::test_support::{CapturedEvent, CapturedLogs};
use aster_forge_middleware::request_id::actix::RequestIdMiddleware;
use aster_yggdrasil_model::types::user::{AvatarSource, UserRole, UserStatus};

fn finished(logs: &CapturedLogs) -> Vec<CapturedEvent> {
    logs.events()
        .into_iter()
        .filter(|event| event.message == "request finished")
        .collect()
}

async fn call_ok(
    logs: &CapturedLogs,
    req: actix_test::TestRequest,
) -> (CapturedLogs, actix_web::dev::ServiceResponse) {
    let app = actix_test::init_service(
        App::new()
            .wrap(RequestResultLog)
            .wrap(RequestIdMiddleware)
            .route(
                "/api/items/{id}",
                web::get().to(|req: actix_web::HttpRequest| async move {
                    tracing::Span::current().record("account_id", 42_i64);
                    req.extensions_mut().insert(auth_user(42));
                    HttpResponse::Ok().finish()
                }),
            )
            .route(
                "/api/missing",
                web::get().to(|| async {
                    Err::<HttpResponse, AsterError>(AsterError::record_not_found_code(
                        AsterErrorCode::MinecraftProfileNotFound,
                        "profile not found",
                    ))
                }),
            )
            .route(
                "/api/marked",
                web::get().to(|| async {
                    let mut response = HttpResponse::BadRequest().finish();
                    mark_error_code(&mut response, "custom_code");
                    response
                }),
            )
            .route(
                "/health",
                web::get().to(|| async { HttpResponse::Ok().finish() }),
            ),
    )
    .await;
    let response = logs
        .capture_future(actix_test::call_service(&app, req.to_request()))
        .await;
    (logs.clone(), response)
}

fn auth_user(id: i64) -> AuthUserInfo {
    AuthUserInfo {
        id,
        username: "scope-user".to_string(),
        email: "scope-user@example.com".to_string(),
        email_standing: UserEmailStanding::Proven,
        email_change_pending: false,
        role: UserRole::User,
        operator_scopes: Vec::new(),
        status: UserStatus::Active,
        must_change_password: false,
        has_password: true,
        profile: UserProfileInfo {
            display_name: None,
            avatar: AvatarInfo {
                source: AvatarSource::None,
                url_512: None,
                url_1024: None,
                version: 0,
            },
        },
    }
}

#[actix_web::test]
async fn a_successful_api_request_emits_one_completion_event_with_the_route_pattern() {
    let logs = CapturedLogs::new();
    let request = actix_test::TestRequest::get().uri("/api/items/canary-secret?token=x");
    let app_logs = logs.clone();
    let (logs, response) = call_ok(&app_logs, request).await;
    assert!(response.status().is_success());

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.level, Level::Debug);
    assert_eq!(event.field("method"), Some("GET"));
    assert_eq!(event.field("route"), Some("/api/items/{id}"));
    assert_eq!(event.field("status"), Some("200"));
    assert!(event.field("duration_ms").is_some());
    assert_eq!(event.field("user_id"), Some("42"));
    assert_eq!(event.field("error_code"), None);
    assert!(event.field("request_id").is_some());
    let header_id = response
        .headers()
        .get(header::HeaderName::from_static("x-request-id"))
        .and_then(|value| value.to_str().ok())
        .expect("request id header");
    assert_eq!(event.field("request_id"), Some(header_id));
    assert!(!logs.text().contains("canary"));
    // The event lives inside the request span and the span carries the authenticated account.
    let span = &event.spans[0];
    assert_eq!(span.name, "request");
    assert!(
        span.fields
            .iter()
            .any(|(field, value)| *field == "account_id" && value == "42")
    );
}

#[actix_web::test]
async fn an_error_response_carries_its_api_error_code() {
    let logs = CapturedLogs::new();
    let request = actix_test::TestRequest::get().uri("/api/missing");
    let app_logs = logs.clone();
    let (logs, response) = call_ok(&app_logs, request).await;
    assert_eq!(response.status().as_u16(), 404);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("status"), Some("404"));
    assert_eq!(
        event.field("error_code"),
        Some(AsterErrorCode::MinecraftProfileNotFound.as_str())
    );
    assert_eq!(event.field("user_id"), None);
}

#[actix_web::test]
async fn a_marked_error_response_carries_its_explicit_code() {
    let logs = CapturedLogs::new();
    let request = actix_test::TestRequest::get().uri("/api/marked");
    let app_logs = logs.clone();
    let (logs, response) = call_ok(&app_logs, request).await;
    assert_eq!(response.status().as_u16(), 400);
    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    assert_eq!(events[0].field("error_code"), Some("custom_code"));
}

#[actix_web::test]
async fn a_bare_error_status_falls_back_to_its_status_classification() {
    let logs = CapturedLogs::new();
    let request = actix_test::TestRequest::get().uri("/api/not-registered");
    let app_logs = logs.clone();
    let (logs, response) = call_ok(&app_logs, request).await;
    assert_eq!(response.status().as_u16(), 404);
    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    assert_eq!(events[0].field("route"), Some("unmatched"));
    assert_eq!(events[0].field("error_code"), Some("not_found"));
}

#[actix_web::test]
async fn requests_outside_the_api_prefix_emit_no_completion_event() {
    let logs = CapturedLogs::new();
    let request = actix_test::TestRequest::get().uri("/health");
    let app_logs = logs.clone();
    let (logs, response) = call_ok(&app_logs, request).await;
    assert!(response.status().is_success());
    assert!(finished(&logs).is_empty(), "{}", logs.text());
}

#[actix_web::test]
async fn an_error_returned_from_a_middleware_emits_a_completion_event() {
    let logs = CapturedLogs::new();
    let inner = actix_web::dev::fn_service(|_req: ServiceRequest| async move {
        Err::<ServiceResponse, Error>(AsterError::auth_admin_required("admin role required").into())
    });
    let logged = RequestResultLog
        .new_transform(inner)
        .await
        .expect("the request logger should build");
    let service = RequestIdMiddleware
        .new_transform(logged)
        .await
        .expect("the request id middleware should build");
    let request = actix_test::TestRequest::get()
        .uri("/api/v1/admin/overview?secret=canary")
        .to_srv_request();
    let error = logs
        .capture_future(async { service.call(request).await })
        .await
        .expect_err("the inner error propagates");
    assert_eq!(error.error_response().status().as_u16(), 403);

    let events = finished(&logs);
    assert_eq!(events.len(), 1, "{}", logs.text());
    let event = &events[0];
    assert_eq!(event.field("status"), Some("403"));
    assert_eq!(
        event.field("error_code"),
        Some(AsterErrorCode::AuthAdminRequired.as_str())
    );
    assert!(event.field("request_id").is_some());
    assert!(!logs.text().contains("canary"));
}
