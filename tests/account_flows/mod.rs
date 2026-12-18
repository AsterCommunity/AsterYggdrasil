//! Route tests of the account flows on Forge: activation, invitations, the password reset, the
//! email change, the registration window and setup. Each file covers one flow; the helpers below
//! drive the app over HTTP only.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

pub mod activation;
pub mod email_change;
pub mod invitation;
pub mod launcher;
pub mod registration_window;
pub mod reset;
pub mod reverify;
pub mod setup;
pub mod source;

use std::time::Duration;

use actix_web::test;
use serde_json::{Value, json};

use aster_forge_mail::testing::MemoryMailSender;
use aster_yggdrasil::runtime::AppState;

/// A test state whose public site URL is the test app's own origin
/// ([`crate::common::BROWSER_ORIGIN`]): a mailed link points at it, and a flow that mails one
/// refuses without it. The account flows take it at once, as a configuration reload would. The
/// mailbox is the one the state sends through.
pub async fn setup_site() -> (AppState, MemoryMailSender) {
    let (state, mailbox) = crate::common::setup_with_mailbox().await;
    serve_site(&state);
    (state, mailbox)
}

/// [`setup_site`] on `clock`: Forge's stores (accounts, links, allowances) date their rows by it,
/// for a test that lets a window or a lifetime pass.
pub async fn setup_site_on(
    clock: &aster_forge_utils::time::ManualClock,
) -> (AppState, MemoryMailSender) {
    let mailbox = MemoryMailSender::default();
    let state = crate::common::setup_with_clock(clock, mailbox.sender()).await;
    serve_site(&state);
    (state, mailbox)
}

/// Sets `state`'s public site URL to the test app's own origin, as [`setup_site`] does.
pub fn serve_site(state: &AppState) {
    crate::common::apply_setting(
        state,
        aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
        &format!(r#"["{}"]"#, crate::common::BROWSER_ORIGIN),
    );
}

/// The password every account in these tests registers with.
pub const PASSWORD: &str = "password1234";

/// One answer: the status, the JSON body (`Null` when there is none) and the access cookie.
pub struct Answer {
    pub status: u16,
    pub body: Value,
    pub access: Option<String>,
}

impl Answer {
    /// The answer's stable error code (`""` for a success).
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or_default()
    }
}

/// Sends `req` and collects its [`Answer`], whether a route answered or a middleware refused it.
pub async fn call<S, B>(app: &S, req: actix_http::Request) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let resp = match test::try_call_service(app, req).await {
        Ok(resp) => resp,
        Err(refused) => {
            let response = refused.error_response();
            let bytes = actix_web::body::to_bytes(response.into_body())
                .await
                .unwrap_or_default();
            return Answer {
                status: refused.as_response_error().status_code().as_u16(),
                body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
                access: None,
            };
        }
    };
    let status = resp.status().as_u16();
    let access = crate::common::extract_cookie(&resp, "ygg-access");
    let bytes = test::read_body(resp).await;
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Answer {
        status,
        body,
        access,
    }
}

/// A request from a client address, signed in with `bearer` when given.
pub fn request(
    method: actix_web::http::Method,
    uri: &str,
    bearer: Option<&str>,
) -> test::TestRequest {
    let req = crate::common::request::default()
        .method(method)
        .uri(uri)
        .peer_addr("127.0.0.1:12345".parse().expect("peer address"));
    match bearer {
        Some(token) => req.insert_header(crate::common::bearer_header(token)),
        None => req,
    }
}

/// `POST uri` with a JSON body.
pub async fn post<S, B>(app: &S, uri: &str, bearer: Option<&str>, body: Value) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        request(actix_web::http::Method::POST, uri, bearer)
            .set_json(body)
            .to_request(),
    )
    .await
}

/// `POST uri` with a JSON body from a page of `origin`, as a browser sends a form.
pub async fn post_from<S, B>(app: &S, uri: &str, origin: &str, body: Value) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        request(actix_web::http::Method::POST, uri, None)
            .insert_header(("Origin", origin))
            .set_json(body)
            .to_request(),
    )
    .await
}

/// `GET uri` (or another body-less method).
pub async fn send<S, B>(
    app: &S,
    method: actix_web::http::Method,
    uri: &str,
    bearer: Option<&str>,
) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(app, request(method, uri, bearer).to_request()).await
}

/// Sets a runtime setting through the admin API.
pub async fn set_config<S, B>(app: &S, admin: &str, key: &str, value: Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let answer = call(
        app,
        request(
            actix_web::http::Method::PUT,
            &format!("/api/v1/admin/config/{key}"),
            Some(admin),
        )
        .set_json(json!({ "value": value }))
        .to_request(),
    )
    .await;
    assert_eq!(answer.status, 200, "set {key}: {}", answer.body);
}

/// Registers through `POST /auth/register`, from a page of the site.
pub async fn register<S, B>(app: &S, username: &str, email: &str) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    post_from(
        app,
        "/api/v1/auth/register",
        crate::common::BROWSER_ORIGIN,
        json!({ "username": username, "email": email, "password": PASSWORD }),
    )
    .await
}

/// Signs in through `POST /auth/login`.
pub async fn login<S, B>(app: &S, identifier: &str, password: &str) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    post(
        app,
        "/api/v1/auth/login",
        None,
        json!({ "identifier": identifier, "password": password }),
    )
    .await
}

/// The administrator's view of the account named `username`, if it exists.
pub async fn admin_view<S, B>(app: &S, admin: &str, username: &str) -> Option<Value>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let answer = send(
        app,
        actix_web::http::Method::GET,
        &format!("/api/v1/admin/users?keyword={username}&limit=50"),
        Some(admin),
    )
    .await;
    assert_eq!(answer.status, 200, "list users: {}", answer.body);
    answer.body["data"]["items"]
        .as_array()
        .expect("user items")
        .iter()
        .find(|user| user["username"] == username)
        .cloned()
}

/// The secret of the newest link mailed to `address` whose URL contains `marker` (for example
/// `/app/activate#token=`). Forge's deferred worker composes the mail after the request answers,
/// so this drains the outbox until the mail arrives.
pub async fn mailed_link(
    state: &AppState,
    mailbox: &MemoryMailSender,
    address: &str,
    marker: &str,
) -> String {
    for _ in 0..100 {
        crate::common::flush_mail_outbox(state).await;
        let found = mailbox
            .messages()
            .iter()
            .rev()
            .filter(|message| message.to.address == address)
            .find_map(|message| crate::common::extract_token_from_mail_message(message, marker));
        if let Some(token) = found {
            return token;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no mail to {address} with a link containing {marker}");
}
