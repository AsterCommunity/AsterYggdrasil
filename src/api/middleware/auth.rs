//! JWT authentication middleware.

use actix_web::{
    Error, HttpMessage, ResponseError as _,
    dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready},
    web,
};
use futures::future::{LocalBoxFuture, Ready, ok};
use std::rc::Rc;

use crate::errors::AsterError;
use crate::runtime::AppState;
use crate::services::auth::local;

/// Authentication middleware that resolves the request's session (the access
/// cookie or a bearer token, through Forge's browser session transport) into an
/// authenticated user for the wrapped routes.
///
/// With the access cookie, an unsafe method passes only from a trusted source
/// with the double-submit token (Forge's checks). The resolved user is stored in
/// the request extensions; routes without a valid session get the mapped auth
/// error rendered here as a response — the same envelope a handler-level
/// check would have produced — never a propagated service error.
pub struct JwtAuth;

impl<S> Transform<S, ServiceRequest> for JwtAuth
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type InitError = ();
    type Transform = JwtAuthMiddleware<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ok(JwtAuthMiddleware {
            service: Rc::new(service),
        })
    }
}

/// Service produced by [`JwtAuth`]; performs the per-request authentication.
pub struct JwtAuthMiddleware<S> {
    service: Rc<S>,
}

impl<S> Service<ServiceRequest> for JwtAuthMiddleware<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse, Error = Error> + 'static,
{
    type Response = ServiceResponse;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let svc = self.service.clone();

        Box::pin(async move {
            let state = match req.app_data::<web::Data<AppState>>() {
                Some(state) => state.clone(),
                None => {
                    let error = AsterError::internal_error("AppState not found");
                    return Ok(req.into_response(error.error_response()));
                }
            };
            let user = match local::current_user(state.get_ref(), req.request()).await {
                Ok(signed_in) => {
                    local::auth_request_user_info(state.get_ref(), signed_in.user()).await
                }
                Err(error) => Err(error),
            };
            match user {
                Ok(user) => {
                    // Forge's request span declares `account_id = _` for the authenticated
                    // account; the completion event carries the same id as `user_id`, read
                    // from the request extensions or the slot that survives the error path.
                    tracing::Span::current().record("account_id", user.id);
                    if let Some(observation) =
                        req.extensions()
                            .get::<crate::api::middleware::request_log::RequestObservation>()
                    {
                        observation.record_account(user.id);
                    }
                    req.extensions_mut().insert(user);
                    svc.call(req).await
                }
                // The auth failure renders here instead of propagating as a
                // service error: a scope-wrapped route answers the exact
                // envelope its handler-level 401s always produced, for
                // ordinary clients and for tests that read the response.
                Err(error) => Ok(req.into_response(error.error_response())),
            }
        })
    }
}
