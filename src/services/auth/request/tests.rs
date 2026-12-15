use actix_web::{App, HttpRequest, HttpResponse, test as actix_test, web};
use aster_forge_auth::browser::BrowserRefusal;
use aster_forge_middleware::client_ip::actix::ClientAddressMiddleware;
use aster_forge_utils::net::TrustedProxies;

use super::{BrowserHeaders, bearer_token, refusal_error};
use crate::api::error_code::AsterErrorCode;

/// What the handler saw of its request, as Forge would read it.
async fn echo(req: HttpRequest) -> HttpResponse {
    let headers = match BrowserHeaders::of(&req) {
        Ok(headers) => headers,
        Err(_) => return HttpResponse::InternalServerError().finish(),
    };
    let request = headers.request();
    HttpResponse::Ok().body(format!(
        "{}|{}|{:?}|{:?}|{:?}|{}",
        request.method,
        request.cookie_headers.join(";"),
        request.origin,
        request.csrf_token,
        request.authorization,
        request.request_origin.is("http://panel.test"),
    ))
}

#[actix_web::test]
async fn the_headers_go_to_forge_as_they_came() {
    let app = actix_test::init_service(
        App::new()
            .wrap(ClientAddressMiddleware::new(TrustedProxies::default()))
            .route("/", web::post().to(echo)),
    )
    .await;
    let request = actix_test::TestRequest::post()
        .uri("/")
        .peer_addr("198.51.100.20:12345".parse().unwrap())
        .insert_header(("Host", "panel.test"))
        .insert_header(("Origin", "http://panel.test"))
        .insert_header(("X-CSRF-Token", "token"))
        .insert_header(("Authorization", "Bearer abc"))
        .append_header(("Cookie", "ygg-access=a"))
        .append_header(("Cookie", "ygg-csrf=token"))
        .to_request();
    let body = actix_test::call_and_read_body(&app, request).await;
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "POST|ygg-access=a;ygg-csrf=token|Some(\"http://panel.test\")|Some(\"token\")|\
         Some(\"Bearer abc\")|true"
    );
}

/// Without the client-address middleware there is no request origin: a wiring bug, refused.
#[actix_web::test]
async fn a_request_without_the_middleware_is_refused() {
    let app = actix_test::init_service(App::new().route("/", web::post().to(echo))).await;
    let response = actix_test::call_service(
        &app,
        actix_test::TestRequest::post().uri("/").to_request(),
    )
    .await;
    assert_eq!(response.status(), 500);
}

#[test]
fn refusals_keep_the_panels_codes() {
    for (refusal, code) in [
        (BrowserRefusal::CsrfMissing, AsterErrorCode::AuthCsrfMissing),
        (BrowserRefusal::CsrfInvalid, AsterErrorCode::AuthCsrfInvalid),
        (BrowserRefusal::UntrustedSource, AsterErrorCode::Forbidden),
        (BrowserRefusal::MalformedSource, AsterErrorCode::Forbidden),
    ] {
        assert_eq!(refusal_error(refusal).api_error_code(), code, "{refusal:?}");
    }
}

#[test]
fn a_launcher_token_comes_from_the_bearer_header_only() {
    let req = actix_test::TestRequest::get()
        .insert_header(("Authorization", "Bearer launcher-token"))
        .insert_header(("Cookie", "ygg-access=cookie-token"))
        .to_http_request();
    assert_eq!(bearer_token(&req).as_deref(), Some("launcher-token"));
    let cookie_only = actix_test::TestRequest::get()
        .insert_header(("Cookie", "ygg-access=cookie-token"))
        .to_http_request();
    assert_eq!(bearer_token(&cookie_only), None);
}
