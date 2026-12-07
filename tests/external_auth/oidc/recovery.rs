//! External-auth recovery as a browser drives it: the flow token from the login redirect plus
//! the per-flow binding cookie set next to it, which every later recovery request sends back.

use actix_web::{body::MessageBody, dev::ServiceResponse, test};
use serde_json::Value;

use super::TEST_BROWSER_ORIGIN;
use crate::common;

pub const RECOVERY_COOKIE_PREFIX: &str = "aster_external_recovery_";
pub const RECOVERY_COOKIE_PATH: &str = "/api/v1/auth/external-auth";

/// A recovery flow as the browser that started it holds it.
#[derive(Clone, Debug)]
pub struct RecoveryBrowser {
    /// Flow token from the redirect's `flow` parameter.
    pub flow_token: String,
    /// Name of the per-flow binding cookie.
    pub cookie_name: String,
    /// Proof stored in that cookie.
    pub cookie_value: String,
}

impl RecoveryBrowser {
    /// `Cookie` request header value carrying the binding proof.
    pub fn cookie_header(&self) -> String {
        format!("{}={}", self.cookie_name, self.cookie_value)
    }

    /// The same flow token seen from a browser without the binding cookie.
    pub fn without_cookie(&self) -> RecoveryBrowser {
        RecoveryBrowser {
            cookie_value: String::new(),
            ..self.clone()
        }
    }

    fn cookie(&self) -> Option<(&'static str, String)> {
        (!self.cookie_value.is_empty()).then(|| ("Cookie", self.cookie_header()))
    }
}

/// `(name, value, raw header)` of every recovery binding cookie the response sets or clears.
pub fn recovery_set_cookies<B>(resp: &ServiceResponse<B>) -> Vec<(String, String, String)> {
    resp.headers()
        .get_all(actix_web::http::header::SET_COOKIE)
        .filter_map(|value| value.to_str().ok())
        .filter_map(|raw| {
            let pair = raw.split(';').next()?;
            let (name, value) = pair.split_once('=')?;
            name.starts_with(RECOVERY_COOKIE_PREFIX)
                .then(|| (name.to_string(), value.to_string(), raw.to_string()))
        })
        .collect()
}

/// Names of the recovery binding cookies the response clears: an empty value that expires at
/// once (`Max-Age=0` exactly) on the recovery path.
pub fn cleared_recovery_cookies<B>(resp: &ServiceResponse<B>) -> Vec<String> {
    recovery_set_cookies(resp)
        .into_iter()
        .filter(|(_, value, raw)| {
            let attributes: Vec<(String, String)> = raw
                .split(';')
                .skip(1)
                .map(|attribute| {
                    let (key, value) = attribute.split_once('=').unwrap_or((attribute, ""));
                    (key.trim().to_ascii_lowercase(), value.trim().to_string())
                })
                .collect();
            value.is_empty()
                && attributes.contains(&("max-age".to_string(), "0".to_string()))
                && attributes.contains(&("path".to_string(), RECOVERY_COOKIE_PATH.to_string()))
        })
        .map(|(name, _, _)| name)
        .collect()
}

fn recovery_redirect<B>(resp: &ServiceResponse<B>, status: &str) -> RecoveryBrowser {
    assert_eq!(resp.status(), 302);
    let location = resp
        .headers()
        .get("Location")
        .and_then(|value| value.to_str().ok())
        .expect("recovery redirect location should exist");
    assert!(
        location.starts_with(&format!(
            "http://localhost:8080/app/login?external_auth={status}"
        )),
        "unexpected recovery redirect {location}"
    );
    assert!(common::extract_cookie(resp, "aster_access").is_none());
    assert!(common::extract_cookie(resp, "aster_refresh").is_none());
    let parsed = reqwest::Url::parse(location).expect("redirect location should parse");
    let flow_token = parsed
        .query_pairs()
        .find(|(key, _)| key == "flow")
        .map(|(_, value)| value.into_owned())
        .expect("recovery redirect should include flow token");
    let set: Vec<_> = recovery_set_cookies(resp)
        .into_iter()
        .filter(|(_, value, _)| !value.is_empty())
        .collect();
    assert_eq!(set.len(), 1, "exactly one binding cookie should be set");
    let (cookie_name, cookie_value, raw) = set.into_iter().next().expect("one cookie");
    assert!(
        raw.contains("HttpOnly"),
        "binding cookie must be HttpOnly: {raw}"
    );
    assert!(
        raw.contains("SameSite=Lax"),
        "binding cookie must be Lax: {raw}"
    );
    assert!(
        raw.contains(&format!("Path={RECOVERY_COOKIE_PATH}")),
        "binding cookie must be scoped to the recovery routes: {raw}"
    );
    assert!(
        raw.contains("Max-Age=1800"),
        "binding cookie lifetime: {raw}"
    );
    assert!(
        !raw.contains(&flow_token),
        "the cookie must not carry the flow token"
    );
    RecoveryBrowser {
        flow_token,
        cookie_name,
        cookie_value,
    }
}

/// The recovery flow an `email_required` callback redirect hands the browser.
pub fn oidc_email_required_flow<B>(resp: &ServiceResponse<B>) -> RecoveryBrowser {
    recovery_redirect(resp, "email_required")
}

/// The pending link a confirm for an existing account hands the browser.
pub fn oidc_link_pending_flow<B>(resp: &ServiceResponse<B>) -> RecoveryBrowser {
    recovery_redirect(resp, "link_pending")
}

pub async fn start_oidc_email_verification<S, B, E>(
    app: &S,
    browser: &RecoveryBrowser,
    email: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut req = test::TestRequest::post()
        .uri("/api/v1/auth/external-auth/email-verification/start")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN));
    if let Some(cookie) = browser.cookie() {
        req = req.insert_header(cookie);
    }
    let req = req
        .set_json(serde_json::json!({
            "flow_token": browser.flow_token,
            "email": email
        }))
        .to_request();
    test::call_service(app, req).await
}

pub async fn assert_start_oidc_email_verification_ok<S, B, E>(
    app: &S,
    browser: &RecoveryBrowser,
    email: &str,
) where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let resp = start_oidc_email_verification(app, browser, email).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["message"],
        "external auth email verification email sent"
    );
}

/// Opens the verification link, from the initiating browser when `browser` is given, or from
/// a browser without any recovery cookie when it is `None`.
pub async fn confirm_oidc_email_verification<S, B, E>(
    app: &S,
    token: &str,
    browser: Option<&RecoveryBrowser>,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/external-auth/email-verification/confirm?token={}",
            urlencoding::encode(token)
        ))
        .peer_addr("127.0.0.1:12345".parse().unwrap());
    if let Some(cookie) = browser.and_then(RecoveryBrowser::cookie) {
        req = req.insert_header(cookie);
    }
    test::call_service(app, req.to_request()).await
}

pub async fn link_oidc_with_password<S, B, E>(
    app: &S,
    browser: &RecoveryBrowser,
    identifier: &str,
    password: &str,
) -> ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let mut req = test::TestRequest::post()
        .uri("/api/v1/auth/external-auth/password-link")
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap());
    if let Some(cookie) = browser.cookie() {
        req = req.insert_header(cookie);
    }
    let req = req
        .set_json(serde_json::json!({
            "flow_token": browser.flow_token,
            "identifier": identifier,
            "password": password
        }))
        .to_request();
    test::call_service(app, req).await
}
