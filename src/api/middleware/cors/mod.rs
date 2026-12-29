//! Product boundary for runtime CORS middleware.
//!
//! `aster_forge_middleware::cors::actix` owns the Actix middleware mechanics: origin parsing,
//! preflight validation, response header application, and `Vary` handling. This module keeps
//! Yggdrasil-specific concerns at the edge by injecting `AppState`, runtime config policy,
//! product static-asset exemptions, dynamic CSRF header names, and `AsterError` mapping.

mod constants;

use actix_web::{
    Error,
    body::{EitherBody, MessageBody},
    dev::{Service, ServiceRequest, ServiceResponse, Transform},
    web,
};
use aster_forge_middleware::cors::actix::{RuntimeCors as ForgeRuntimeCors, RuntimeCorsConfig};
use aster_forge_middleware::cors::{CorsMiddlewareError, CorsMiddlewareErrorKind};
use futures::future::Ready;

use self::constants::{ALLOWED_HEADERS, ALLOWED_METHODS, EXPOSE_HEADERS};
use crate::config::cors::BROWSER_EXTENSION_ORIGIN_SCHEMES;
use crate::errors::AsterError;
use crate::runtime::AppState;

/// Runtime-configured CORS middleware for Yggdrasil's API.
///
/// Wraps the Forge runtime CORS implementation with Yggdrasil policy: origins
/// come from runtime config at request time, allowed headers include Forge's
/// CSRF header, static-asset paths are exempt, and CORS failures map to
/// `AsterError`.
pub struct RuntimeCors;

impl<S, B> Transform<S, ServiceRequest> for RuntimeCors
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
    B: MessageBody + 'static,
{
    type Response = ServiceResponse<EitherBody<B>>;
    type Error = Error;
    type InitError = ();
    type Transform = <ForgeRuntimeCors as Transform<S, ServiceRequest>>::Transform;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ForgeRuntimeCors::new(runtime_cors_config()).new_transform(service)
    }
}

fn runtime_cors_config() -> RuntimeCorsConfig {
    RuntimeCorsConfig::new(
        |req| {
            let state = req
                .app_data::<web::Data<AppState>>()
                .ok_or_else(|| AsterError::internal_error("AppState not found"))?;
            Ok(state.get_ref().runtime_config.as_ref().cors_policy())
        },
        is_cors_exempt_path,
        map_cors_error,
    )
    .additional_origin_schemes(BROWSER_EXTENSION_ORIGIN_SCHEMES.iter().copied())
    .allowed_methods(ALLOWED_METHODS.iter().copied())
    .allowed_headers(ALLOWED_HEADERS.iter().copied())
    .exposed_headers(EXPOSE_HEADERS.iter().copied())
}

/// Paths that serve the app, the landing page, or their static files and do
/// not need CORS enforcement: everything outside the backend route families.
fn is_cors_exempt_path(path: &str) -> bool {
    !crate::api::routes::frontend::is_reserved_backend_path(path)
}

fn map_cors_error(error: CorsMiddlewareError) -> Error {
    match error.kind() {
        CorsMiddlewareErrorKind::InvalidRequest => AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::ValidationRequestOriginInvalid,
            error.message(),
        ),
        CorsMiddlewareErrorKind::InvalidResponse | CorsMiddlewareErrorKind::InvalidPolicy => {
            AsterError::internal_error(error.message())
        }
    }
    .into()
}
