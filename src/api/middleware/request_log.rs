//! Unified request-outcome log for the product API.
//!
//! Every request whose path starts with `/api/` emits exactly one `debug` event when it
//! finishes, carrying the request id, method, matched route pattern, status, duration, the
//! authenticated user id when one is present, and the stable failure classification on an
//! error status. Health probes, static assets, the frontend surface and API docs lie outside
//! `/api/` and emit no per-request event. Handlers keep only domain events; they never write
//! request-entry or request-completion lines of their own.
//!
//! The middleware lives inside Forge's `RequestIdMiddleware` span so the event carries the
//! request context. The route is always the matched actix pattern (never the raw path, which
//! can carry tokens or identifiers).

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use actix_web::http::StatusCode;
use actix_web::{
    Error, HttpMessage, HttpResponse,
    dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready},
};
use aster_forge_middleware::request_id::RequestId;
use aster_forge_utils::numbers::duration_to_u64_millis_saturating;
use futures::future::{LocalBoxFuture, Ready, ok};

use crate::errors::AsterError;
use crate::services::auth::local::AuthUserInfo;

/// Path prefix whose finished requests produce a completion event.
pub(crate) const LOGGED_PATH_PREFIX: &str = "/api/";

/// Stable failure classification carried in a response's extensions until [`RequestResultLog`]
/// reads it. Site APIs attach the `AsterErrorCode` wire value, Yggdrasil endpoints the
/// protocol error name, and rate-limit answers `rate_limited` / `TooManyRequestsException`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RequestErrorCode(pub(crate) &'static str);

/// Request-scoped observation filled by `JwtAuth` (the resolved account) and by middleware
/// that returns an actix error after routing (the matched route). The completion event reads
/// it on the error path too, where actix consumes the request before this middleware sees the
/// error (a service-level refusal such as `RequireAdmin`).
#[derive(Clone, Default)]
pub(crate) struct RequestObservation {
    account: Arc<AtomicI64>,
    route: Arc<std::sync::Mutex<Option<String>>>,
}

impl RequestObservation {
    /// Records the authenticated user id; ids are positive, so zero means unset.
    pub(crate) fn record_account(&self, user_id: i64) {
        self.account.store(user_id, Ordering::Relaxed);
    }

    /// The recorded user id, when an authenticated session was resolved.
    pub(crate) fn account(&self) -> Option<i64> {
        match self.account.load(Ordering::Relaxed) {
            0 => None,
            user_id => Some(user_id),
        }
    }

    /// Records the matched route template for an error path that discards the request.
    fn record_route(&self, route: Option<String>) {
        if let Some(route) = route
            && let Ok(mut slot) = self.route.lock()
        {
            *slot = Some(route);
        }
    }

    /// The recorded route template, when one was captured before the request was dropped.
    fn route(&self) -> Option<String> {
        self.route.lock().ok().and_then(|slot| slot.clone())
    }
}

/// Captures the matched route template before a middleware returns an actix error, so the
/// completion event can still name the route.
pub(crate) fn record_refusal_route(req: &ServiceRequest) {
    if let Some(observation) = req.extensions().get::<RequestObservation>() {
        observation.record_route(req.match_pattern());
    }
}

/// Marks `response` as a failure with the stable classification `code`.
pub(crate) fn mark_error_code(response: &mut HttpResponse, code: &'static str) {
    response.extensions_mut().insert(RequestErrorCode(code));
}

/// Marks `response` as a failure carrying the product wire code `code`.
pub(crate) fn mark_aster_error(
    response: &mut HttpResponse,
    code: crate::api::error_code::AsterErrorCode,
) {
    mark_error_code(response, code.as_str());
}

/// The generic classification for a bare error response that carries no explicit code.
fn status_classification(status: StatusCode) -> Option<&'static str> {
    if !status.is_client_error() && !status.is_server_error() {
        return None;
    }
    Some(match status {
        StatusCode::BAD_REQUEST => "bad_request",
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
        StatusCode::CONFLICT => "conflict",
        StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
        StatusCode::TOO_MANY_REQUESTS => "rate_limited",
        StatusCode::INTERNAL_SERVER_ERROR => "internal_server_error",
        StatusCode::BAD_GATEWAY => "bad_gateway",
        StatusCode::SERVICE_UNAVAILABLE => "service_unavailable",
        other if other.is_server_error() => "server_error",
        _ => "client_error",
    })
}

/// Middleware that writes one structured completion event per finished `/api/*` request.
pub struct RequestResultLog;

impl<S, B> Transform<S, ServiceRequest> for RequestResultLog
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = Error;
    type InitError = ();
    type Transform = RequestResultLogMiddleware<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ok(RequestResultLogMiddleware {
            service: Rc::new(service),
        })
    }
}

/// Service wrapper installed by [`RequestResultLog`].
pub struct RequestResultLogMiddleware<S> {
    service: Rc<S>,
}

/// Fields shared by the success and error paths of the completion event.
struct Completion<'a> {
    request_id: Option<&'a str>,
    method: &'a str,
    route: &'a str,
    status: u16,
    duration_ms: u64,
    user_id: Option<i64>,
    error_code: Option<&'static str>,
}

impl Completion<'_> {
    fn emit(&self) {
        tracing::debug!(
            request_id = self.request_id,
            method = self.method,
            route = self.route,
            status = self.status,
            duration_ms = self.duration_ms,
            user_id = self.user_id,
            error_code = self.error_code,
            "request finished"
        );
    }
}

impl<S, B> Service<ServiceRequest> for RequestResultLogMiddleware<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let svc = self.service.clone();
        let log = req.path().starts_with(LOGGED_PATH_PREFIX);
        let started = log.then(Instant::now);
        let method = req.method().clone();
        let request_id = log.then(|| {
            req.extensions()
                .get::<RequestId>()
                .map(|id| id.as_str().to_owned())
        });
        let observation = RequestObservation::default();
        if log {
            req.extensions_mut().insert(observation.clone());
        }

        Box::pin(async move {
            let result = svc.call(req).await;
            if let Some(started) = started {
                let duration_ms = duration_to_u64_millis_saturating(started.elapsed());
                let request_id = request_id.flatten();
                let method = method.as_str();
                match &result {
                    Ok(response) => {
                        let route = response
                            .request()
                            .match_pattern()
                            .unwrap_or_else(|| "unmatched".to_owned());
                        let status = response.status();
                        let error_code = response
                            .response()
                            .extensions()
                            .get::<RequestErrorCode>()
                            .map(|code| code.0)
                            .or_else(|| status_classification(status));
                        let user_id = response
                            .request()
                            .extensions()
                            .get::<AuthUserInfo>()
                            .map(|user| user.id)
                            .or_else(|| observation.account());
                        Completion {
                            request_id: request_id.as_deref(),
                            method,
                            route: &route,
                            status: status.as_u16(),
                            duration_ms,
                            user_id,
                            error_code,
                        }
                        .emit();
                    }
                    Err(error) => {
                        let status = error.as_response_error().status_code();
                        let error_code = error
                            .as_error::<AsterError>()
                            .map(|error| error.api_error_code().as_str())
                            .or_else(|| status_classification(status));
                        let route = observation
                            .route()
                            .unwrap_or_else(|| "unmatched".to_owned());
                        Completion {
                            request_id: request_id.as_deref(),
                            method,
                            route: &route,
                            status: status.as_u16(),
                            duration_ms,
                            user_id: observation.account(),
                            error_code,
                        }
                        .emit();
                    }
                }
            }
            result
        })
    }
}

#[cfg(test)]
mod tests;
