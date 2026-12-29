//! Integration tests for runtime CORS middleware.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::{http::header, test};
use serde_json::Value;

const EXPECTED_EXPOSE_HEADERS: &str = "content-length, etag, x-request-id";

macro_rules! set_config {
    ($app:expr, $token:expr, $key:expr, $value:expr $(,)?) => {{
        let req = crate::common::request::put()
            .uri(&format!("/api/v1/admin/config/{}", $key))
            .insert_header(common::bearer_header(&$token))
            .set_json(serde_json::json!({ "value": $value }))
            .to_request();
        test::call_service(&$app, req).await
    }};
}

macro_rules! enable_cors {
    ($app:expr, $token:expr $(,)?) => {{
        let resp = set_config!($app, $token, "cors_enabled", "true");
        assert_eq!(resp.status(), 200);
    }};
}

fn header_contains<B>(
    resp: &actix_web::dev::ServiceResponse<B>,
    name: header::HeaderName,
    value: &str,
) {
    let actual = resp
        .headers()
        .get(name)
        .unwrap()
        .to_str()
        .unwrap()
        .to_ascii_lowercase();
    assert!(
        actual.contains(&value.to_ascii_lowercase()),
        "expected header to contain '{value}', got '{actual}'"
    );
}

fn expected_allow_headers() -> String {
    format!(
        "authorization, accept, content-type, range, timeout, {}, x-request-id",
        aster_forge_auth::browser::CSRF_HEADER
    )
}

#[actix_web::test]
async fn runtime_cors_defaults_passthrough_cross_origin_actual_request() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/health")
        .insert_header((header::ORIGIN, "https://app.example.com"))
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    assert!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
}

#[actix_web::test]
async fn runtime_cors_same_origin_origin_header_is_not_blocked() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/health")
        .insert_header((header::HOST, "localhost:8080"))
        .insert_header((header::ORIGIN, "http://localhost:8080"))
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    assert!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
}

#[actix_web::test]
async fn runtime_cors_hot_reload_updates_whitelist_and_max_age() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://app.example.com/"]),
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["config"]["value"],
        serde_json::json!(["https://app.example.com"])
    );

    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/health")
        .insert_header((header::ORIGIN, "https://app.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "GET"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .unwrap()
            .to_str()
            .unwrap(),
        "https://app.example.com"
    );
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_MAX_AGE)
            .unwrap()
            .to_str()
            .unwrap(),
        "3600"
    );

    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://dashboard.example.com"]),
    );
    assert_eq!(resp.status(), 200);

    let resp = set_config!(app, token, "cors_max_age_secs", "600");
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/health")
        .insert_header((header::ORIGIN, "https://app.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "GET"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);

    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/health")
        .insert_header((header::ORIGIN, "https://dashboard.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "GET"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .unwrap()
            .to_str()
            .unwrap(),
        "https://dashboard.example.com"
    );
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_MAX_AGE)
            .unwrap()
            .to_str()
            .unwrap(),
        "600"
    );
}

/// Each key writes on its own, but the wildcard-with-credentials combination
/// is refused at the write path itself (the check delegates to the kernel's
/// policy validation), so the admin hears back immediately; the kernel's
/// build-time refusal remains as the backstop for values that reach the store
/// another way.
#[actix_web::test]
async fn runtime_cors_credentials_require_explicit_origin_list() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let resp = set_config!(app, token, "cors_allowed_origins", serde_json::json!(["*"]),);
    assert_eq!(resp.status(), 200);

    let resp = set_config!(app, token, "cors_allow_credentials", "true");
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "config.validation_failed");
}

#[actix_web::test]
async fn runtime_cors_adds_credentials_header_for_allowed_origin() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://panel.example.com"]),
    );
    assert_eq!(resp.status(), 200);

    let resp = set_config!(app, token, "cors_allow_credentials", "true");
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/check")
        .insert_header((header::ORIGIN, "https://panel.example.com"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .unwrap()
            .to_str()
            .unwrap(),
        "https://panel.example.com"
    );
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            .unwrap()
            .to_str()
            .unwrap(),
        "true"
    );
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_EXPOSE_HEADERS)
            .unwrap()
            .to_str()
            .unwrap(),
        EXPECTED_EXPOSE_HEADERS
    );
}

#[actix_web::test]
async fn runtime_cors_wildcard_allows_any_origin_without_credentials() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let resp = set_config!(app, token, "cors_allowed_origins", serde_json::json!(["*"]),);
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/health")
        .insert_header((header::ORIGIN, "https://random.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "GET"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .unwrap()
            .to_str()
            .unwrap(),
        "*"
    );
    assert!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            .is_none()
    );
}

#[actix_web::test]
async fn runtime_cors_rejects_unknown_requested_header() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://panel.example.com"]),
    );
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/health")
        .insert_header((header::ORIGIN, "https://panel.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "GET"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_HEADERS, "x-not-allowed"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
}

#[actix_web::test]
async fn runtime_cors_preflight_lists_expected_methods_and_headers() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://panel.example.com"]),
    );
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/health")
        .insert_header((header::ORIGIN, "https://panel.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "PATCH"))
        .insert_header((
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization, x-request-id",
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    header_contains(&resp, header::ACCESS_CONTROL_ALLOW_METHODS, "PATCH");
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
            .unwrap()
            .to_str()
            .unwrap(),
        expected_allow_headers()
    );
}

#[actix_web::test]
async fn runtime_cors_preflight_accepts_current_csrf_header_name() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://panel.example.com"]),
    );
    assert_eq!(resp.status(), 200);

    let csrf_header = aster_forge_auth::browser::CSRF_HEADER.to_ascii_lowercase();
    let req = crate::common::request::default()
        .method(actix_web::http::Method::OPTIONS)
        .uri("/api/v1/auth/profile")
        .insert_header((header::ORIGIN, "https://panel.example.com"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "PATCH"))
        .insert_header((header::ACCESS_CONTROL_REQUEST_HEADERS, csrf_header))
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 204);
    assert_eq!(
        resp.headers()
            .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
            .unwrap()
            .to_str()
            .unwrap(),
        expected_allow_headers()
    );
}

#[actix_web::test]
async fn runtime_cors_invalid_origin_header_answers_specific_code() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);
    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(["https://panel.example.com"]),
    );
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/health")
        .insert_header((
            header::ORIGIN,
            header::HeaderValue::from_bytes(b"\xff").expect("an opaque header value"),
        ))
        .to_request();
    let resp = match test::try_call_service(&app, req).await {
        Err(error) => error.error_response(),
        Ok(_) => panic!("an unreadable Origin header is refused"),
    };
    assert_eq!(resp.status(), 400);
    let bytes = actix_web::body::to_bytes(resp.into_body())
        .await
        .expect("the refusal body should read");
    let body: Value = serde_json::from_slice(&bytes).expect("the refusal body should be JSON");
    assert_eq!(body["code"], "validation.request_origin_invalid");
}

#[actix_web::test]
async fn runtime_cors_allows_configured_browser_extension_origins() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    enable_cors!(app, token);

    let origins = [
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop",
        "moz-extension://11111111-1111-1111-1111-111111111111",
        "safari-web-extension://example-extension-id",
    ];
    let resp = set_config!(
        app,
        token,
        "cors_allowed_origins",
        serde_json::json!(origins),
    );
    assert_eq!(resp.status(), 200);

    for origin in origins {
        let req = crate::common::request::default()
            .method(actix_web::http::Method::OPTIONS)
            .uri("/health")
            .insert_header((header::ORIGIN, origin))
            .insert_header((header::ACCESS_CONTROL_REQUEST_METHOD, "GET"))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 204);
        assert_eq!(
            resp.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .unwrap()
                .to_str()
                .unwrap(),
            origin
        );
    }
}
