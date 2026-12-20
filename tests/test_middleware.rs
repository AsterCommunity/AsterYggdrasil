//! Integration tests for API middleware.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::{App, body::to_bytes, http::header, test, web};
use aster_forge_middleware::security_headers::{
    REFERRER_POLICY_VALUE, X_CONTENT_TYPE_OPTIONS_VALUE, X_FRAME_OPTIONS_VALUE,
};
use aster_yggdrasil::api::{
    error_code::AsterErrorCode,
    routes::frontend::{FRONTEND_CSP_HEADER, FRONTEND_CSP_META},
};

#[actix_web::test]
async fn jwt_auth_missing_token_returns_api_error() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/config")
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 401);
    assert_eq!(body["code"], AsterErrorCode::AuthTokenInvalid.as_str());
    assert!(body["data"].is_null());
    assert!(body["internal_code"].is_null());
}

#[actix_web::test]
async fn jwt_auth_invalid_token_returns_api_error() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/config")
        .insert_header(("Authorization", "Bearer fake.token.here"))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 401);
    assert_eq!(body["code"], AsterErrorCode::AuthTokenInvalid.as_str());
    // auth_token_invalid carries no retryability metadata; error object omitted
    assert!(body["error"].is_null());
    assert!(body["internal_code"].is_null());
}

/// The `/me` scope keeps Forge's cookie-write contract under the scope-level
/// `JwtAuth` wrap: an unsafe cookie request without the double-submit token is
/// refused with the rendered `auth.csrf_missing` envelope (never a service
/// error), and the same request carrying the CSRF cookie's value as the header
/// succeeds. Pinning both sides guards the route-consolidation middleware: the
/// rendered failure is what the panel's CSRF extraction depends on, and the
/// success side proves the wrap adds no gate of its own.
#[actix_web::test]
async fn me_scope_cookie_writes_require_and_accept_the_csrf_token() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let (access_token, _refresh) = register_and_login!(app);
    let cookies = common::access_cookie_header(&access_token);

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(("Cookie", cookies.clone()))
        .set_json(serde_json::json!({ "name": "csrfpin" }))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], AsterErrorCode::AuthCsrfMissing.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(("Cookie", cookies))
        .insert_header(common::csrf_header_for(&access_token))
        .set_json(serde_json::json!({ "name": "csrfpin" }))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 200, "the CSRF-carrying write must succeed: {body}");
    assert_eq!(body["code"], "success");
    assert_eq!(body["data"]["name"], "csrfpin");
}

#[actix_web::test]
async fn global_security_headers_are_applied() {
    let state = common::setup().await;
    let app = create_test_app!(state);

    let req = crate::common::request::get().uri("/health").to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("X-Frame-Options")
            .and_then(|value| value.to_str().ok()),
        Some(X_FRAME_OPTIONS_VALUE)
    );
    assert_eq!(
        resp.headers()
            .get("Referrer-Policy")
            .and_then(|value| value.to_str().ok()),
        Some(REFERRER_POLICY_VALUE)
    );
    assert_eq!(
        resp.headers()
            .get("X-Content-Type-Options")
            .and_then(|value| value.to_str().ok()),
        Some(X_CONTENT_TYPE_OPTIONS_VALUE)
    );
    assert!(
        !resp
            .headers()
            .contains_key(header::STRICT_TRANSPORT_SECURITY)
    );
}

#[actix_web::test]
async fn frontend_index_sets_csp_header_and_meta() {
    let state = common::setup().await;
    let app = test::init_service(App::new().app_data(web::Data::new(state)).service(
        aster_yggdrasil::api::routes::frontend::routes(web::Data::new(
            aster_yggdrasil::api::routes::frontend::FrontendSite::embedded(),
        )),
    ))
    .await;

    let req = crate::common::request::get().uri("/").to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("Content-Security-Policy")
            .and_then(|value| value.to_str().ok()),
        Some(FRONTEND_CSP_HEADER)
    );

    let body = to_bytes(resp.into_body()).await.unwrap();
    let html = String::from_utf8(body.to_vec()).unwrap();
    let escaped_csp = FRONTEND_CSP_META.replace('\'', "&#39;");
    assert!(
        html.contains(&format!(
            "<meta http-equiv=\"Content-Security-Policy\" content=\"{escaped_csp}\" />"
        )),
        "expected index.html to include CSP meta tag"
    );
    assert!(
        !html.contains("frame-ancestors"),
        "meta CSP should not include header-only frame-ancestors directive"
    );
}

#[actix_web::test]
async fn frontend_csp_constants_split_header_only_directives() {
    assert!(
        FRONTEND_CSP_HEADER.contains("frame-ancestors 'self'"),
        "header CSP should retain frame-ancestors"
    );
    assert!(
        !FRONTEND_CSP_META.contains("frame-ancestors"),
        "meta CSP should exclude frame-ancestors"
    );
    assert!(
        FRONTEND_CSP_META.contains("connect-src 'self' http: https: ws: wss:"),
        "meta CSP should still allow browser connections"
    );
}
