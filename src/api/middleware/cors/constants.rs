//! Runtime CORS middleware constants. The CSRF request header is Forge's
//! (`aster_forge_auth::browser::CSRF_HEADER`), which the page sends back with
//! every unsafe cookie request.

use aster_forge_auth::browser::CSRF_HEADER;

pub(super) const ALLOWED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

pub(super) const ALLOWED_HEADERS: &[&str] = &[
    "authorization",
    "accept",
    "content-type",
    "range",
    "timeout",
    CSRF_HEADER,
    "x-request-id",
];

pub(super) const EXPOSE_HEADERS: &[&str] = &["content-length", "etag", "x-request-id"];
