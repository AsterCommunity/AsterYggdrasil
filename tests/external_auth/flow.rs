//! The external sign-in's routes, driven as a browser drives them: the start's cookie goes
//! with the callback, the mail step and the link page.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use actix_web::{body::MessageBody, dev::ServiceResponse, test};
use aster_forge_mail::testing::MemoryMailSender;
use serde_json::Value;

use crate::common;

/// The browser origin the sign-in's POSTs come from (the public site URL tests configure).
pub const TEST_BROWSER_ORIGIN: &str = "http://localhost:8080";
/// The address the callbacks come from.
const PEER: &str = "127.0.0.1:12345";
/// The external sign-in cookies' name before the per-sign-in suffix: Forge's kind under the
/// product's prefix (no `__Host-` on HTTP).
const SIGN_IN_COOKIE: &str = "ygg-external-sign-in-";
/// The mail step's app page in a mailed link: Forge's link URL, the secret first in the fragment.
const MAILED_MAIL_STEP: &str = "/app/external-auth/confirm-email#token=";
/// The mail step's app page, as the callback's redirect names it.
const MAIL_STEP_PAGE: &str = "http://localhost:8080/app/external-auth/confirm-email?pending=";
/// The link page, as the callback's redirect names it.
const LINK_PAGE: &str = "http://localhost:8080/app/external-auth/link?pending=";
/// The login page's error redirect.
const LOGIN_ERROR: &str = "http://localhost:8080/app/login?external_auth=error";

/// A started sign-in: the provider's authorization URL and the cookie binding the sign-in to
/// the browser that started it (`name=value`).
pub struct StartedSignIn {
    pub authorization_url: String,
    pub browser_cookie: String,
}

/// A sign-in the provider sent back: the callback's `state` and the starting browser's cookie.
pub struct ReturningSignIn {
    pub state: String,
    pub browser_cookie: String,
}

/// Starts a sign-in through `/{kind}/{provider_key}/start`, answering 200 with the sign-in's
/// cookie.
pub async fn start_sign_in<S, B, E>(
    app: &S,
    kind: &str,
    provider_key: &str,
    return_path: &str,
) -> StartedSignIn
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/auth/external-auth/{kind}/{provider_key}/start"
        ))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({ "return_path": return_path }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let browser_cookie = sign_in_cookie(&resp).expect("the start sets the sign-in's cookie");
    let body: Value = test::read_body_json(resp).await;
    StartedSignIn {
        authorization_url: body["data"]["authorization_url"]
            .as_str()
            .expect("the authorization URL is answered")
            .to_string(),
        browser_cookie,
    }
}

/// The sign-in cookie a response sets, as `name=value`.
pub fn sign_in_cookie<B>(resp: &ServiceResponse<B>) -> Option<String> {
    resp.headers()
        .get_all(actix_web::http::header::SET_COOKIE)
        .filter_map(|value| value.to_str().ok())
        .filter_map(|raw| raw.split(';').next())
        .find(|pair| {
            pair.trim_start_matches("__Host-")
                .starts_with(SIGN_IN_COOKIE)
        })
        .map(str::to_string)
}

/// The callback, the same for every provider, with `code=mock-code`, carrying `browser_cookie`
/// when given. It comes
/// as a browser sends the provider's redirect: a cross-site navigation, which the source check
/// refuses, so a callback that signs in can only issue its session with the proof the sign-in
/// hands out (AsterForge#845).
pub async fn finish_callback<S, B, E>(
    app: &S,
    state: &str,
    browser_cookie: Option<&str>,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/auth/external-auth/callback?code=mock-code&state={}",
            urlencoding::encode(state)
        ))
        .peer_addr(PEER.parse().expect("the test peer address parses"))
        .insert_header(("Sec-Fetch-Site", "cross-site"))
        .insert_header(("Sec-Fetch-Mode", "navigate"));
    if let Some(cookie) = browser_cookie {
        req = req.insert_header(("Cookie", cookie.to_string()));
    }
    test::call_service(app, req.to_request()).await
}

/// The redirect's `Location`.
pub fn location<B>(resp: &ServiceResponse<B>) -> String {
    assert_eq!(resp.status(), 302);
    resp.headers()
        .get("Location")
        .and_then(|value| value.to_str().ok())
        .expect("a redirect has a location")
        .to_string()
}

fn assert_no_session<B>(resp: &ServiceResponse<B>) {
    assert!(common::extract_cookie(resp, "ygg-access").is_none());
    assert!(common::extract_cookie(resp, "ygg-refresh").is_none());
}

fn query_value(location: &str, name: &str) -> Option<String> {
    reqwest::Url::parse(location)
        .expect("the redirect location parses")
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// Asserts the callback went back to the login page without a session, and answers the error
/// code it carries (none for a server error).
pub fn assert_error_redirect<B>(resp: &ServiceResponse<B>) -> Option<String> {
    let location = location(resp);
    assert!(
        location.starts_with(LOGIN_ERROR),
        "not the login error redirect: {location}"
    );
    assert_no_session(resp);
    query_value(&location, "code")
}

/// Asserts the callback signed in (session cookies, `auth_redirect=login_success`), and answers
/// where it went and the access token.
pub fn assert_signed_in_redirect<B>(resp: &ServiceResponse<B>) -> (String, String) {
    let location = location(resp);
    assert!(
        location.contains("auth_redirect=login_success"),
        "not a signed-in redirect: {location}"
    );
    let access = common::extract_cookie(resp, "ygg-access").expect("the session is set");
    assert!(common::extract_cookie(resp, "ygg-refresh").is_some());
    (location, access)
}

/// Asserts the callback sent the browser to the mail step without a session, and answers the
/// pending sign-in's id.
pub fn mail_step_pending<B>(resp: &ServiceResponse<B>) -> String {
    let location = location(resp);
    assert!(
        location.starts_with(MAIL_STEP_PAGE),
        "not the mail step: {location}"
    );
    assert_no_session(resp);
    query_value(&location, "pending").expect("the mail step names the pending sign-in")
}

/// Asserts the callback sent the browser to the link page without a session, and answers the
/// pending sign-in's id.
pub fn link_page_pending<B>(resp: &ServiceResponse<B>) -> String {
    let location = location(resp);
    assert!(
        location.starts_with(LINK_PAGE),
        "not the link page: {location}"
    );
    assert_no_session(resp);
    query_value(&location, "pending").expect("the link page names the pending sign-in")
}

/// Asks the mail step to mail a link confirming `email`.
pub async fn request_mail_step<S, B, E>(
    app: &S,
    browser_cookie: &str,
    pending: &str,
    email: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::post()
        .uri("/api/v1/auth/external-auth/email-verification/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(("Cookie", browser_cookie.to_string()))
        .peer_addr(PEER.parse().expect("the test peer address parses"))
        .set_json(serde_json::json!({ "pending": pending, "email": email }))
        .to_request();
    test::call_service(app, req).await
}

/// The last mailed mail-step link's pending id and token, after sending the outbox; `None`
/// when the last mail isn't one.
pub async fn mailed_mail_step_link(
    state: &aster_yggdrasil::runtime::AppState,
    mailbox: &MemoryMailSender,
) -> Option<(String, String)> {
    common::flush_mail_outbox(state).await;
    let message = mailbox.last_message()?;
    let token = common::extract_token_from_mail_message(&message, MAILED_MAIL_STEP)?;
    let pending = common::extract_token_from_mail_message(&message, "&pending=")?;
    Some((pending, token))
}

/// Confirms the mail step with its mailed link, from the browser holding `browser_cookie`
/// (`None`: another browser).
pub async fn confirm_mail_step<S, B, E>(
    app: &S,
    browser_cookie: Option<&str>,
    pending: &str,
    token: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut req = crate::common::request::post()
        .uri("/api/v1/auth/external-auth/email-verification/confirm")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr(PEER.parse().expect("the test peer address parses"))
        .set_json(serde_json::json!({ "pending": pending, "token": token }));
    if let Some(cookie) = browser_cookie {
        req = req.insert_header(("Cookie", cookie.to_string()));
    }
    test::call_service(app, req.to_request()).await
}

/// The cookies of a signed-in browser that also holds the sign-in's cookie.
fn signed_in_cookies(access_token: &str, browser_cookie: &str) -> String {
    format!(
        "{}; {browser_cookie}",
        common::access_cookie_header(access_token)
    )
}

/// The link page's description, for the account signed in with `access_token`.
pub async fn describe_link<S, B, E>(
    app: &S,
    access_token: &str,
    browser_cookie: &str,
    pending: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/auth/external-auth/link?pending={}",
            urlencoding::encode(pending)
        ))
        .insert_header(("Cookie", signed_in_cookies(access_token, browser_cookie)))
        .to_request();
    test::call_service(app, req).await
}

/// Links the pending sign-in to the account signed in with `access_token`.
pub async fn complete_link<S, B, E>(
    app: &S,
    access_token: &str,
    browser_cookie: &str,
    pending: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::post()
        .uri("/api/v1/auth/external-auth/link")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(("Cookie", signed_in_cookies(access_token, browser_cookie)))
        .insert_header(common::csrf_header_for(access_token))
        .peer_addr(PEER.parse().expect("the test peer address parses"))
        .set_json(serde_json::json!({ "pending": pending }))
        .to_request();
    test::call_service(app, req).await
}

/// Declines the pending sign-in from the browser holding `browser_cookie`.
pub async fn decline_link<S, B, E>(
    app: &S,
    browser_cookie: &str,
    pending: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::post()
        .uri("/api/v1/auth/external-auth/link/decline")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(("Cookie", browser_cookie.to_string()))
        .peer_addr(PEER.parse().expect("the test peer address parses"))
        .set_json(serde_json::json!({ "pending": pending }))
        .to_request();
    test::call_service(app, req).await
}

/// The API error code of a JSON error response.
pub async fn error_code<B: MessageBody>(resp: ServiceResponse<B>) -> String {
    let body: Value = test::read_body_json(resp).await;
    body["code"]
        .as_str()
        .expect("an error answers its code")
        .to_string()
}

/// The signed-in account (`GET /auth/me`) of `access_token`.
pub async fn current_user<S, B, E>(app: &S, access_token: &str) -> Value
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(access_token)))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    body["data"].clone()
}

/// The linked sign-ins (`GET /auth/external-auth/links`) of the account of `access_token`.
pub async fn links<S, B, E>(app: &S, access_token: &str) -> Vec<Value>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::get()
        .uri("/api/v1/auth/external-auth/links")
        .insert_header(("Cookie", common::access_cookie_header(access_token)))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    body["data"]["items"]
        .as_array()
        .expect("the links are a page")
        .clone()
}

/// Changes the provider `provider_id` through the administrators' route.
pub async fn update_provider<S, B, E>(app: &S, admin_token: &str, provider_id: i64, change: Value)
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{provider_id}"
        ))
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .set_json(change)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
}

/// Disables the account `user_id` through the administrators' route.
pub async fn disable_account<S, B, E>(app: &S, admin_token: &str, user_id: i64)
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/users/{user_id}"))
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .peer_addr(PEER.parse().expect("the test peer address parses"))
        .set_json(serde_json::json!({ "status": "disabled" }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
}

/// Opens or closes registration on this instance's runtime settings.
pub fn set_registration_open(state: &aster_yggdrasil::runtime::AppState, open: bool) {
    crate::common::apply_setting(
        state,
        aster_yggdrasil::config::auth_runtime::AUTH_ALLOW_USER_REGISTRATION.key(),
        if open { "true" } else { "false" },
    );
}

/// Whether the account an external provider creates must set a first password at its first
/// sign-in (the instance's runtime setting): the default keeps it on.
pub fn set_external_first_password_required(
    state: &aster_yggdrasil::runtime::AppState,
    required: bool,
) {
    crate::common::apply_setting(
        state,
        aster_yggdrasil::config::auth_runtime::AUTH_EXTERNAL_FIRST_PASSWORD_REQUIRED.key(),
        if required { "true" } else { "false" },
    );
}

/// Sets the first password of the session `access_token` names (the account has none): answer
/// the status and body, and read the new session cookies into [`common::extract_cookie`]'s
/// CSRF memory.
pub async fn set_first_password<S, B, E>(
    app: &S,
    access_token: &str,
    new_password: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<actix_http::Request, Response = ServiceResponse<B>, Error = E>,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = crate::common::request::put()
        .uri("/api/v1/auth/password")
        .insert_header(("Cookie", common::access_cookie_header(access_token)))
        .insert_header(common::csrf_header_for(access_token))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({ "new_password": new_password }))
        .to_request();
    test::call_service(app, req).await
}
