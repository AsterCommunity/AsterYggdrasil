//! What Yggdrasil reads of a request itself: a launcher's bearer token, and the answer to a
//! refused browser request. The browser session transport reads the rest through Forge's
//! `aster_forge_middleware::browser::BrowserHeaders` (AsterForge#826): which credential a
//! request carries, the CSRF and source checks and the cookie names are Forge's (AsterForge#788).

use actix_web::HttpRequest;
use actix_web::http::header;
use aster_forge_auth::browser::BrowserRefusal;

use crate::errors::AsterError;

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
