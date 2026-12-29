use actix_web::test as actix_test;
use aster_forge_auth::browser::BrowserRefusal;

use super::{bearer_token, refusal_error};
use crate::api::error_code::AsterErrorCode;

#[test]
fn refusals_keep_the_panels_codes() {
    for (refusal, code) in [
        (BrowserRefusal::CsrfMissing, AsterErrorCode::AuthCsrfMissing),
        (BrowserRefusal::CsrfInvalid, AsterErrorCode::AuthCsrfInvalid),
        (
            BrowserRefusal::UntrustedSource,
            AsterErrorCode::AuthRequestSourceUntrusted,
        ),
        (
            BrowserRefusal::MalformedSource,
            AsterErrorCode::AuthRequestSourceUntrusted,
        ),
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
