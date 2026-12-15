//! JWT authentication middleware.

use actix_web::{
    Error, HttpMessage,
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
/// the request extensions; routes without a valid session fail with the mapped
/// auth error.
pub struct JwtAuth;

impl<S, B> Transform<S, ServiceRequest> for JwtAuth
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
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

impl<S, B> Service<ServiceRequest> for JwtAuthMiddleware<S>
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

        Box::pin(async move {
            let state = req
                .app_data::<web::Data<AppState>>()
                .ok_or_else(|| AsterError::internal_error("AppState not found"))?;
            let signed_in = local::current_user(state.get_ref(), req.request()).await?;
            let user = local::auth_request_user_info(state.get_ref(), signed_in.user()).await?;

            tracing::Span::current().record("user_id", user.id);
            req.extensions_mut().insert(user);

            svc.call(req).await
        })
    }
}
