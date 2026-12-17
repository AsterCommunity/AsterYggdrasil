//! Public frontend bootstrap routes.

use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState as _, AppState};
use crate::services::ops::config;
use actix_web::{HttpRequest, HttpResponse, http::header, web};
use aster_forge_middleware::browser::BrowserHeaders;

/// Registers the unauthenticated `/public` scope with the frontend bootstrap config endpoint,
/// behind the per-IP `public` tier.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/public")
            .wrap(rate_limits.public())
            .route("/frontend-config", web::get().to(frontend_config)),
    );
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/public/frontend-config",
    tag = "public",
    operation_id = "get_public_frontend_config",
    responses(
        (status = 200, description = "Public frontend bootstrap config", body = inline(ApiResponse<config::PublicFrontendConfig>)),
        (status = 429, description = "Per-IP public rate limit"),
    ),
)]
/// Serves the public bootstrap config (branding, captcha, Yggdrasil, texture library, and the
/// name of the CSRF cookie the page sends back, which Forge names for the request's origin)
/// that the web panel fetches before login; responses are cacheable for 60s and vary on credentials.
pub async fn frontend_config(state: web::Data<AppState>, req: HttpRequest) -> Result<HttpResponse> {
    let headers = BrowserHeaders::from_actix(&req)?;
    let csrf_cookie_name = state
        .accounts()
        .browser(state.runtime_config())
        .csrf_cookie_name(&headers.request());
    Ok(public_config_response(config::get_public_frontend_config(
        state.get_ref(),
        csrf_cookie_name,
    )))
}

fn public_config_response<T: serde::Serialize>(data: T) -> HttpResponse {
    HttpResponse::Ok()
        .insert_header((header::CACHE_CONTROL, config::PUBLIC_CONFIG_CACHE_CONTROL))
        .insert_header((header::VARY, "Authorization, Cookie"))
        .json(ApiResponse::ok(data))
}
