//! A request's headers as Forge's browser session transport reads them
//! ([`aster_forge_auth::browser::BrowserRequest`]): Yggdrasil passes them on as they came and
//! never reads a session cookie or a CSRF token itself. Which credential a request
//! carries, the CSRF and source checks and the cookie names are Forge's (AsterForge#788).

use actix_web::http::header::{self, HeaderName};
use actix_web::{HttpMessage, HttpRequest};
use aster_forge_auth::browser::{BrowserRefusal, BrowserRequest, CSRF_HEADER};
use aster_forge_utils::url::RequestOrigin;

use crate::errors::{AsterError, Result};

/// The value Forge reads for a header that is not UTF-8: it never validates.
const NOT_UTF8: &str = "\u{fffd}";

/// The headers of one request, borrowed from it, with the origin Forge's client-address
/// middleware resolved for it.
pub(crate) struct BrowserHeaders<'a> {
    req: &'a HttpRequest,
    cookies: Vec<&'a str>,
    origin: RequestOrigin,
}

impl<'a> BrowserHeaders<'a> {
    /// The headers of `req`.
    ///
    /// # Errors
    ///
    /// An internal error without the request's origin: `ClientAddressMiddleware` is missing (a
    /// wiring bug).
    pub(crate) fn of(req: &'a HttpRequest) -> Result<Self> {
        let origin = request_origin(req)?;
        let cookies = req
            .headers()
            .get_all(header::COOKIE)
            .map(|value| value.to_str().unwrap_or(NOT_UTF8))
            .collect();
        Ok(Self {
            req,
            cookies,
            origin,
        })
    }

    /// The request as Forge's browser session transport takes it.
    pub(crate) fn request(&self) -> BrowserRequest<'_> {
        BrowserRequest {
            method: self.req.method().as_str(),
            cookie_headers: &self.cookies,
            request_origin: &self.origin,
            origin: self.header(&header::ORIGIN),
            referer: self.header(&header::REFERER),
            sec_fetch_site: self.header(&HeaderName::from_static("sec-fetch-site")),
            csrf_token: self.req.headers().get(CSRF_HEADER).map(utf8_or_invalid),
            authorization: self.header(&header::AUTHORIZATION),
        }
    }

    fn header(&self, name: &HeaderName) -> Option<&str> {
        self.req.headers().get(name).map(utf8_or_invalid)
    }
}

/// The origin Forge's client-address middleware resolved for `req`: where a mailed link points
/// while no public origin is configured, and what the source check compares with then.
///
/// # Errors
///
/// An internal error without it: `ClientAddressMiddleware` is missing (a wiring bug).
pub(crate) fn request_origin(req: &HttpRequest) -> Result<RequestOrigin> {
    req.extensions()
        .get::<RequestOrigin>()
        .cloned()
        .ok_or_else(|| {
            AsterError::internal_error(
                "the request has no origin: ClientAddressMiddleware is missing",
            )
        })
}

fn utf8_or_invalid(value: &header::HeaderValue) -> &str {
    value.to_str().unwrap_or(NOT_UTF8)
}

/// A launcher's access token, from `Authorization: Bearer` (the Minecraft services API and the
/// texture upload, where Yggdrasil's own bearer sessions answer, not the browser transport).
pub(crate) fn bearer_token(req: &HttpRequest) -> Option<String> {
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_string)
}

/// A refused browser request's answer (`403`), with the stable codes the panel knows.
pub(crate) fn refusal_error(refusal: BrowserRefusal) -> AsterError {
    match refusal {
        BrowserRefusal::CsrfMissing => AsterError::auth_csrf_missing("the CSRF token is missing"),
        BrowserRefusal::CsrfInvalid => AsterError::auth_csrf_invalid("the CSRF token is invalid"),
        BrowserRefusal::UntrustedSource | BrowserRefusal::MalformedSource => {
            AsterError::auth_forbidden("the request does not come from a trusted origin")
        }
    }
}

#[cfg(test)]
mod tests;
