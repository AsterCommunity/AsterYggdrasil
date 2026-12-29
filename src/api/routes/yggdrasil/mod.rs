//! Yggdrasil protocol routes.

pub(crate) mod authserver;
pub(crate) mod metadata;
pub(crate) mod minecraft_services;
pub(crate) mod profiles;
pub(crate) mod session;
pub(crate) mod texture;

use crate::api::middleware::rate_limit::IpRateLimits;
use crate::services::yggdrasil::session_flow::YggdrasilError;
use actix_web::{HttpRequest, HttpResponse, web};
use aster_yggdrasil_protocol::YggdrasilErrorBody;

pub use authserver::{authenticate, invalidate, refresh, signout, validate};
pub use metadata::metadata;
pub use profiles::{profile_by_name, profiles_by_names};
pub use session::{has_joined, join, profile_by_uuid};
pub use texture::{delete_texture, forwarded_texture_by_hash, texture_by_hash, upload_texture};

/// Registers the Yggdrasil/authlib-injector protocol endpoints: service
/// metadata, authserver token lifecycle, sessionserver join/hasJoined/profile
/// lookup, texture upload/read, and minecraftservices.
///
/// Per-IP `auth` tier on `authserver`: only `authenticate` and `signout`
/// carry it, because only they take a password. `refresh`, `validate` and
/// `invalidate` are exempt: they carry a server-issued random access token
/// that cannot be guessed and reveals nothing about which accounts exist,
/// while launchers (HMCL, PCL) call `validate`/`refresh` on every launch and
/// account switch, often for several accounts at once and from addresses
/// shared behind NAT. A `429` there would block a game launch for a player
/// with a valid session, which the limit exists to protect.
///
/// Per-IP `api` thresholds (own bucket, protocol body) on the texture upload
/// and delete API: a launcher calls it only when the player changes a skin
/// or cape, and an upload decodes and stores an image.
///
/// No tier on the rest: metadata, sessionserver `join`/`hasJoined`, profile
/// and bulk name lookups, `minecraftservices` and texture bytes are what game
/// clients, launchers and game servers call on every launch, join and player
/// render. A game server resolves every joining player and every visible skin
/// from one address, and players behind NAT share theirs, so any per-IP
/// budget sized for one person would reject normal play; these reads are
/// token-authenticated or cheap, cacheable lookups.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.route("", web::get().to(metadata))
        .route("/", web::get().to(metadata))
        .service(
            web::scope("/authserver")
                .service(
                    web::resource("/authenticate")
                        .wrap(rate_limits.yggdrasil_auth())
                        .route(web::post().to(authenticate)),
                )
                .route("/refresh", web::post().to(refresh))
                .route("/validate", web::post().to(validate))
                .route("/invalidate", web::post().to(invalidate))
                .service(
                    web::resource("/signout")
                        .wrap(rate_limits.yggdrasil_auth())
                        .route(web::post().to(signout)),
                ),
        )
        .service(
            web::scope("/sessionserver/session/minecraft")
                .route("/join", web::post().to(join))
                .route("/hasJoined", web::get().to(has_joined))
                .route(
                    "/forwardedTextures/{upstream_id}/{texture_hash}/{ticket}",
                    web::get().to(texture::forwarded_texture_by_hash),
                )
                .route("/profile/{uuid}", web::get().to(profile_by_uuid)),
        )
        .route("/api/profiles/minecraft", web::post().to(profiles_by_names))
        .route(
            "/api/users/profiles/minecraft/{name}",
            web::get().to(profile_by_name),
        )
        .service(
            web::scope("/minecraftservices")
                .route(
                    "/player/certificates",
                    web::post().to(minecraft_services::player_certificates),
                )
                .route(
                    "/publickeys",
                    web::get().to(minecraft_services::public_keys),
                )
                .route("/privileges", web::get().to(minecraft_services::privileges))
                .route(
                    "/player/attributes",
                    web::get().to(minecraft_services::player_attributes),
                )
                .route(
                    "/privacy/blocklist",
                    web::get().to(minecraft_services::privacy_blocklist),
                )
                .default_service(web::to(
                    minecraft_services::minecraft_services_not_found_req,
                )),
        )
        .route(
            "/sessionserver/blockedservers",
            web::get().to(minecraft_services::blocked_servers),
        )
        .service(
            web::resource("/api/user/profile/{uuid}/{texture_type}")
                .wrap(rate_limits.yggdrasil_api())
                .route(web::put().to(upload_texture))
                .route(web::delete().to(delete_texture)),
        )
        .route("/textures/{hash}", web::get().to(texture_by_hash))
        .default_service(web::to(yggdrasil_not_found));
}

async fn yggdrasil_not_found(req: HttpRequest) -> HttpResponse {
    minecraft_services::minecraft_services_not_found_req(req).await
}

fn yggdrasil_error_response(error: YggdrasilError) -> HttpResponse {
    // The protocol crate tracks `http` 1.x while actix-web 4 still speaks 0.2, so cross the
    // boundary through the numeric status. The protocol kinds only ever name 204/400/403/500,
    // all representable; the fallback keeps the response a server error if that ever changes.
    let code = actix_web::http::StatusCode::from_u16(error.status_code().as_u16())
        .unwrap_or(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR);
    if code == actix_web::http::StatusCode::NO_CONTENT {
        return HttpResponse::NoContent().finish();
    }
    if code.is_server_error() {
        tracing::error!(
            kind = ?error.kind(),
            error_message = %error.protocol_message(),
            "yggdrasil request failed"
        );
    } else {
        tracing::warn!(
            kind = ?error.kind(),
            error_message = %error.protocol_message(),
            "yggdrasil request failed"
        );
    }
    let mut response = HttpResponse::build(code).json(YggdrasilErrorBody {
        error: error.protocol_error_name(),
        error_message: error.protocol_message(),
        cause: None,
    });
    crate::api::middleware::request_log::mark_error_code(
        &mut response,
        error.protocol_error_name(),
    );
    response
}
