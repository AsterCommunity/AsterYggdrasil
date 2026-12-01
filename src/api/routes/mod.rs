//! API route registration.

pub mod account;
pub mod admin;
pub mod auth;
pub mod frontend;
pub mod health;
pub mod permissions;
pub mod profiles;
pub mod public;
pub mod texture_library;
pub mod texture_preview;
pub mod wardrobe;
pub mod yggdrasil;

use crate::api::middleware::rate_limit::IpRateLimits;
use actix_web::web;

/// Registers the `/api` service tree: shared query config, every route group
/// (auth, account, profiles, wardrobe, texture library, public, admin), and the API 404 fallback.
///
/// `rate_limits` is the process-wide per-IP limiter set from `AppState`; the
/// auth groups and the admin scope wrap their routes with its tiers.
pub fn configure_api(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.app_data(crate::api::common::project_query_config())
        .configure(|cfg| auth::external::configure(cfg, rate_limits))
        .configure(|cfg| auth::configure(cfg, rate_limits))
        .configure(account::configure)
        .configure(permissions::configure)
        .configure(profiles::configure)
        .configure(wardrobe::configure)
        .configure(texture_library::configure)
        .configure(texture_preview::configure)
        .configure(public::configure)
        .service(admin::routes(rate_limits))
        .default_service(web::to(crate::api::common::api_not_found));
}
