//! What Yggdrasil reads of a request itself: a launcher's bearer token, the request's resolved
//! origin, and the answer to a refused browser request. The browser session transport reads the
//! rest through Forge's `aster_forge_middleware::browser::BrowserHeaders` (AsterForge#826): which
//! credential a request carries, the CSRF and source checks and the cookie names are Forge's
//! (AsterForge#788).

use actix_web::http::header;
use actix_web::{HttpMessage, HttpRequest};
use aster_forge_auth::browser::BrowserRefusal;
use aster_forge_middleware::browser::MissingRequestOrigin;
use aster_forge_utils::url::RequestOrigin;

use crate::errors::{AsterError, Result};

/// A launcher's access token, from `Authorization: Bearer` (the Minecraft services API and the
/// texture upload, where Yggdrasil's own bearer sessions answer, not the browser transport).
pub(crate) fn bearer_token(req: &HttpRequest) -> Option<String> {
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_string)
}

/// The origin Forge's client-address middleware resolved for `req`: which configured public
/// origin a mailed link points at (the one it names, else the first).
///
/// # Errors
///
/// An internal error without it: `ClientAddressMiddleware` is missing (a wiring bug).
pub(crate) fn request_origin(req: &HttpRequest) -> Result<RequestOrigin> {
    Ok(req
        .extensions()
        .get::<RequestOrigin>()
        .cloned()
        .ok_or(MissingRequestOrigin)?)
}

/// A refused browser request's answer (`403`), with the stable codes the panel knows.
pub(crate) fn refusal_error(refusal: BrowserRefusal) -> AsterError {
    match refusal {
        BrowserRefusal::CsrfMissing => AsterError::auth_csrf_missing("the CSRF token is missing"),
        BrowserRefusal::CsrfInvalid => AsterError::auth_csrf_invalid("the CSRF token is invalid"),
        BrowserRefusal::UntrustedSource | BrowserRefusal::MalformedSource => {
            AsterError::auth_forbidden_code(
                crate::api::error_code::AsterErrorCode::AuthRequestSourceUntrusted,
                "the request does not come from a trusted origin",
            )
        }
    }
}

#[cfg(test)]
mod tests;
