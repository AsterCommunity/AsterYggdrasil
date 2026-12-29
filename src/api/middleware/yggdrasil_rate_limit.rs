//! The Yggdrasil protocol's `429`. Every password attempt (`authenticate`, `signout`) takes from
//! the identifier's attempt bucket inside Forge's credential verifier (AsterForge#743), so the
//! protocol keeps no per-username limiter of its own.

use aster_forge_middleware::rate_limit::RateLimitRejection;
use aster_yggdrasil_protocol::YggdrasilErrorBody;

/// The Yggdrasil `429` (`TooManyRequestsException` + `Retry-After`), shared
/// by the per-IP limiter and Forge's login backoff and attempt bucket so a
/// launcher sees one shape for all of them.
///
/// Provenance (verified against the authlib-injector wiki, 2026-12-22): the
/// spec's "错误信息格式 / Error Message Format" section defines only the
/// general error-body shape (`error` / `errorMessage` / optional `cause`,
/// which [`YggdrasilErrorBody`] follows) and its exception table covers 403
/// and 400 business errors; it prescribes no rate-limit response at all —
/// it only recommends rate-limiting `authenticate`/`signout` without a body.
/// The spec also names no 429 error string, and no other Yggdrasil
/// implementation sets an ecosystem standard here (Blessing Skin's
/// yggdrasil-api throttles with a 403 `ForbiddenOperationException`; HMCL
/// matches no rate-limit error name). `TooManyRequestsException` is
/// therefore this server's own name in the spec's `…Exception` style, kept
/// for wire stability: launchers already see it from this endpoint, and
/// changing a stable error name would break them for no conformance gain.
pub fn too_many_requests_response(retry_after_seconds: u64) -> actix_web::HttpResponse {
    let mut response = actix_web::HttpResponse::TooManyRequests()
        .insert_header(("Retry-After", retry_after_seconds.to_string()))
        .json(too_many_requests_body(retry_after_seconds));
    crate::api::middleware::request_log::mark_error_code(&mut response, "TooManyRequestsException");
    response
}

/// Rejection factory for the per-IP limiter on Yggdrasil endpoints; Forge has
/// already set the status and `Retry-After` on the builder.
pub fn ip_rate_limit_response(
    rejection: RateLimitRejection,
    mut response: actix_web::HttpResponseBuilder,
) -> actix_web::HttpResponse {
    let mut response = response.json(too_many_requests_body(rejection.retry_after_seconds()));
    crate::api::middleware::request_log::mark_error_code(&mut response, "TooManyRequestsException");
    response
}

fn too_many_requests_body(retry_after_seconds: u64) -> YggdrasilErrorBody {
    YggdrasilErrorBody {
        error: "TooManyRequestsException",
        error_message: format!("Too many requests. Retry after {retry_after_seconds} seconds."),
        cause: None,
    }
}
