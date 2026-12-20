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

use crate::api::middleware::auth::JwtAuth;
use crate::api::middleware::rate_limit::IpRateLimits;
use actix_web::web;

/// Registers the `/api` service tree: the two project trees (`/me` for the
/// current-user persona, `/pub` for anonymous reads), the auth tree, the
/// content-addressed image scope, the admin scope, and the API 404 fallback.
///
/// `rate_limits` is the process-wide per-IP limiter set from `AppState`.
///
/// Every tree states its guard shape at the scope that owns it, so each
/// request meets exactly one tier and one authentication decision, readable
/// from the registration:
///
/// * `/api/v1/me/**` — the current-user persona. The whole scope carries
///   `JwtAuth` plus the per-IP `api` tier (the tier wraps outside the auth
///   check, so an over-limit client never spends a token verification);
///   handlers read the resolved user from the request extensions and none
///   re-authenticates.
/// * `/api/v1/pub/**` — anonymous reads. `texture-library` and
///   `frontend-config` carry the per-IP `public` tier; `texture-previews`
///   carries none ([`texture_preview::configure`] states why).
/// * `/api/v1/auth/**` — credential and auth-flow endpoints, each wrapped
///   with exactly one tier (`auth` for credential steps, `api` for
///   session-authenticated management, `public` for bootstrap reads), as the
///   [`auth::configure`] doc details. The `external-auth` subtree is nested
///   inside this scope so actix's prefix-first matching never depends on
///   registration order.
/// * `/api/v1/texture-images/{hash}` — content-addressed public bytes, no
///   per-IP tier, same rationale as texture previews.
/// * `/api/v1/admin/**` — administrator operations behind the admin scope's
///   own guard.
///
/// The Yggdrasil protocol tree mounts separately at `/api/yggdrasil` and
/// never enters this config.
pub fn configure_api(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.app_data(crate::api::common::project_query_config())
        .configure(|cfg| configure_me_tree(cfg, rate_limits))
        .configure(|cfg| configure_pub_tree(cfg, rate_limits))
        .configure(|cfg| auth::configure(cfg, rate_limits))
        .configure(texture_images::configure)
        .service(admin::routes(rate_limits))
        .default_service(web::to(crate::api::common::api_not_found));
}

/// The current-user tree at `/api/v1/me`: the signed-in user's account
/// surface — overview, audit trail and bans at the root, then their Minecraft
/// profiles, wardrobe, and permission dictionary scopes. One `JwtAuth` + `api`
/// tier wrap on the scope covers every route; the subscopes carry none of
/// their own.
fn configure_me_tree(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/me")
            .wrap(JwtAuth)
            .wrap(rate_limits.api())
            .configure(account::configure)
            .configure(profiles::configure)
            .configure(wardrobe::configure)
            .configure(permissions::configure)
            .route(
                "/texture-reports",
                web::post().to(texture_library::create_texture_report),
            ),
    );
}

/// The public-read tree at `/api/v1/pub`: anonymous reads. Tiering is per
/// subtree because texture previews deliberately carry none.
fn configure_pub_tree(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/pub")
            .configure(|cfg| texture_library::configure(cfg, rate_limits))
            .configure(texture_preview::configure)
            .configure(|cfg| public::configure(cfg, rate_limits)),
    );
}
