//! The Yggdrasil protocol's `429`. Every password attempt (`authenticate`, `signout`) takes from
//! the identifier's attempt bucket inside Forge's credential verifier (AsterForge#743), so the
//! protocol keeps no per-username limiter of its own.

use aster_forge_middleware::rate_limit::RateLimitRejection;
use aster_yggdrasil_protocol::YggdrasilErrorBody;

/// The Yggdrasil `429` (`TooManyRequestsException` + `Retry-After`), shared
/// by the per-IP limiter and Forge's login backoff and attempt bucket so a
/// launcher sees one shape for all of them.
pub fn too_many_requests_response(retry_after_seconds: u64) -> actix_web::HttpResponse {
    actix_web::HttpResponse::TooManyRequests()
        .insert_header(("Retry-After", retry_after_seconds.to_string()))
        .json(too_many_requests_body(retry_after_seconds))
}

/// Rejection factory for the per-IP limiter on Yggdrasil endpoints; Forge has
/// already set the status and `Retry-After` on the builder.
pub fn ip_rate_limit_response(
    rejection: RateLimitRejection,
    mut response: actix_web::HttpResponseBuilder,
) -> actix_web::HttpResponse {
    response.json(too_many_requests_body(rejection.retry_after_seconds()))
}

fn too_many_requests_body(retry_after_seconds: u64) -> YggdrasilErrorBody {
    YggdrasilErrorBody {
        error: "TooManyRequestsException",
        error_message: format!("Too many requests. Retry after {retry_after_seconds} seconds."),
        cause: None,
    }
}

