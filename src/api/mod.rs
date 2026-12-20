//! API layer.

pub(crate) mod cache;
mod common;
pub mod dto;
pub mod error_code;
/// Alias surface re-exporting [`error_code`] under the `ApiErrorCode` name
/// alongside the original path.
pub mod api_error_code {
    pub use super::error_code::AsterErrorCode as ApiErrorCode;
    pub use super::error_code::*;
}
pub mod http;
pub mod middleware;
#[cfg(all(debug_assertions, feature = "openapi"))]
pub mod openapi;
pub mod response;
pub mod routes;

use crate::config::yggdrasil::DEFAULT_YGGDRASIL_API_ROOT;
use actix_web::web;

/// Root of the versioned project API surface. Every project route lives under this
/// prefix; the Yggdrasil protocol tree mounts separately at [`DEFAULT_YGGDRASIL_API_ROOT`].
pub(crate) const API_V1_ROOT: &str = "/api/v1";

/// Registers every HTTP service: the Yggdrasil protocol scope, the `/api/v1`
/// project scope, health routes, and (in debug openapi builds) the API docs
/// and embedded frontend. `rate_limits` is the process-wide per-IP limiter
/// set (`AppState::ip_rate_limits`), so every worker shares its quota state.
pub fn configure(
    cfg: &mut web::ServiceConfig,
    observability: &aster_forge_metrics::ObservabilityConfig,
    frontend: &web::Data<routes::frontend::FrontendSite>,
    rate_limits: &middleware::rate_limit::IpRateLimits,
) {
    cfg.service(
        web::scope(DEFAULT_YGGDRASIL_API_ROOT)
            .configure(|cfg| routes::yggdrasil::configure(cfg, rate_limits)),
    );

    cfg.service(web::scope(API_V1_ROOT).configure(|cfg| routes::configure_api(cfg, rate_limits)))
        .service(routes::health::routes(observability));

    #[cfg(all(debug_assertions, feature = "openapi"))]
    configure_openapi(cfg);

    cfg.service(routes::frontend::routes(frontend.clone()));
}

#[cfg(all(debug_assertions, feature = "openapi"))]
fn configure_openapi(cfg: &mut web::ServiceConfig) {
    use actix_web::HttpResponse;
    use utoipa::OpenApi;
    use utoipa_swagger_ui::SwaggerUi;

    let spec = openapi::ApiDoc::openapi();
    let spec_clone = spec.clone();
    cfg.service(web::scope("/api-docs").route(
        "/openapi.json",
        web::get().to(move || {
            let spec = spec_clone.clone();
            async move { HttpResponse::Ok().json(spec) }
        }),
    ));
    cfg.service(SwaggerUi::new("/swagger-ui/{_:.*}").url("/api-docs/openapi.json", spec));
}
