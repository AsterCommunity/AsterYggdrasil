//! API route registration.

pub mod account;
pub mod admin;
pub mod auth;
pub mod frontend;
pub mod health;
pub mod permissions;
pub mod profiles;
pub mod public;
pub mod texture_images;
pub mod texture_library;
pub mod texture_preview;
pub mod wardrobe;
pub mod yggdrasil;

use crate::api::middleware::rate_limit::IpRateLimits;
use actix_web::web;

/// Registers the `/api` service tree: shared query config, every route group
/// (auth, account, profiles, wardrobe, texture library, public, admin), and the API 404 fallback.
///
/// `rate_limits` is the process-wide per-IP limiter set from `AppState`. Each
/// route group wraps its routes with exactly one tier: `auth` for credential
/// and auth-flow endpoints, `public` for anonymous reads, `api` for the
/// session-authenticated site API, the admin scope included. Generated
/// texture previews carry none (see [`texture_preview::configure`]).
pub fn configure_api(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.app_data(crate::api::common::project_query_config())
        .configure(|cfg| auth::external::configure(cfg, rate_limits))
        .configure(|cfg| auth::configure(cfg, rate_limits))
        .configure(|cfg| account::configure(cfg, rate_limits))
        .configure(|cfg| permissions::configure(cfg, rate_limits))
        .configure(|cfg| profiles::configure(cfg, rate_limits))
        .configure(|cfg| wardrobe::configure(cfg, rate_limits))
        .configure(|cfg| texture_library::configure(cfg, rate_limits))
        .configure(texture_preview::configure)
        .configure(texture_images::configure)
        .configure(|cfg| public::configure(cfg, rate_limits))
        .service(admin::routes(rate_limits))
        .default_service(web::to(crate::api::common::api_not_found));
}
