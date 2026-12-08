//! Yggdrasil protocol routes.

pub(crate) mod minecraft_services;
pub(crate) mod texture;

use crate::api::dto::validate_request;
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::runtime::AppState;
use crate::services::auth::credentials::{self, CredentialCheck};
use crate::services::{
    ops::audit::AuditRequestInfo,
    yggdrasil::session_flow::{self, YggdrasilError, YggdrasilErrorKind},
};
use actix_web::{HttpRequest, HttpResponse, web};
use aster_yggdrasil_protocol::{
    YggdrasilAuthenticateReq, YggdrasilErrorBody, YggdrasilHasJoinedQuery, YggdrasilJoinReq,
    YggdrasilProfileQuery, YggdrasilRefreshReq, YggdrasilSignoutReq, YggdrasilTokenReq,
};

pub use texture::{delete_texture, forwarded_texture_by_hash, texture_by_hash, upload_texture};

const YGGDRASIL_METADATA_CACHE_CONTROL: &str = "no-cache, no-store, must-revalidate";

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
        .service(
            web::scope("/minecraftservices")
                .route(
                    "/player/certificates",
                    web::post().to(minecraft_services::player_certificates),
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

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/yggdrasil",
    tag = "yggdrasil",
    operation_id = "yggdrasil_metadata",
    responses(
        (status = 200, description = "authlib-injector Yggdrasil service metadata", body = aster_yggdrasil_protocol::YggdrasilMetaResp),
    ),
)]
/// Serves the authlib-injector service metadata document describing this
/// server's endpoint URLs and capabilities, marked must-revalidate.
pub async fn metadata(state: web::Data<AppState>) -> HttpResponse {
    tracing::debug!("serving yggdrasil metadata");
    HttpResponse::Ok()
        .insert_header(("Cache-Control", YGGDRASIL_METADATA_CACHE_CONTROL))
        .json(session_flow::metadata(state.get_ref()))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/authenticate",
    tag = "yggdrasil",
    operation_id = "yggdrasil_authenticate",
    request_body = YggdrasilAuthenticateReq,
    responses(
        (status = 200, description = "Yggdrasil access token and available profiles", body = aster_yggdrasil_protocol::YggdrasilAuthenticateResp),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid credentials or forbidden profile", body = YggdrasilErrorBody),
        (status = 429, description = "Per-IP rate limit, per-username rate limit or login failure backoff", body = YggdrasilErrorBody),
    ),
)]
/// Authenticates a player by name and password (`authserver/authenticate`),
/// returning a Yggdrasil access token and the account's available profiles.
///
/// Order: per-IP limit (route middleware) -> per-username token bucket ->
/// request validation -> credential verifier (login failure backoff of the
/// identifier and client source, then the password). A request the IP limit
/// rejects never reaches the backoff, so it neither counts as a failure nor
/// extends a running block.
pub async fn authenticate(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilAuthenticateReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        username_len = body.username.len(),
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        request_user = body.request_user,
        "received yggdrasil authenticate request"
    );
    // A name that does not parse reaches no account: the credential verifier
    // refuses it before any lookup or hash, so it needs no bucket, and the
    // per-IP limit bounds such requests.
    if let Some(identifier) = credentials::parse_identifier(&body.username)
        && let Some(rejection) = state
            .yggdrasil_rate_limiter()
            .check_authenticate(&identifier)
            .await
    {
        tracing::warn!(
            username_hash = %aster_forge_crypto::sha256_hex(identifier.canonical().as_bytes()),
            retry_after_seconds = rejection.retry_after_seconds(),
            "yggdrasil authenticate request rate limited"
        );
        return rejection.into_response();
    }
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil authenticate request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    // The credential verifier checks the login failure backoff of the
    // identifier and client source after the per-username token bucket and
    // request validation, before any account lookup or password hash.
    match session_flow::authenticate(state.get_ref(), body, &req).await {
        Ok(CredentialCheck::Completed(response)) => {
            tracing::debug!(
                available_profile_count = response.available_profiles.len(),
                selected_profile = response.selected_profile.is_some(),
                includes_user = response.user.is_some(),
                "yggdrasil authenticate request completed"
            );
            HttpResponse::Ok().json(response)
        }
        Ok(CredentialCheck::BackingOff {
            retry_after_seconds,
        }) => crate::api::middleware::yggdrasil_rate_limit::too_many_requests_response(
            retry_after_seconds,
        ),
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/refresh",
    tag = "yggdrasil",
    operation_id = "yggdrasil_refresh",
    request_body = YggdrasilRefreshReq,
    responses(
        (status = 200, description = "Refreshed Yggdrasil access token", body = aster_yggdrasil_protocol::YggdrasilRefreshResp),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid or forbidden token", body = YggdrasilErrorBody),
    ),
)]
/// Renews a Yggdrasil access token with its client token
/// (`authserver/refresh`), optionally switching the selected profile.
pub async fn refresh(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilRefreshReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        has_selected_profile = body.selected_profile.is_some(),
        request_user = body.request_user,
        "received yggdrasil refresh request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil refresh request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::refresh(state.get_ref(), body, &req).await {
        Ok(response) => {
            tracing::debug!(
                selected_profile = response.selected_profile.is_some(),
                includes_user = response.user.is_some(),
                "yggdrasil refresh request completed"
            );
            HttpResponse::Ok().json(response)
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/validate",
    tag = "yggdrasil",
    operation_id = "yggdrasil_validate",
    request_body = YggdrasilTokenReq,
    responses(
        (status = 204, description = "Token is valid"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid token", body = YggdrasilErrorBody),
    ),
)]
/// Checks whether a Yggdrasil access token is still usable
/// (`authserver/validate`), answering 204 when it is.
pub async fn validate(
    state: web::Data<AppState>,
    body: web::Json<YggdrasilTokenReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        "received yggdrasil validate request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil validate request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::validate(state.get_ref(), body).await {
        Ok(()) => {
            tracing::debug!("yggdrasil validate request completed");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/invalidate",
    tag = "yggdrasil",
    operation_id = "yggdrasil_invalidate",
    request_body = YggdrasilTokenReq,
    responses(
        (status = 204, description = "Token invalidated or already unusable"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid token", body = YggdrasilErrorBody),
    ),
)]
/// Revokes one Yggdrasil access token (`authserver/invalidate`), succeeding
/// even when the token is already unusable.
pub async fn invalidate(
    state: web::Data<AppState>,
    body: web::Json<YggdrasilTokenReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        "received yggdrasil invalidate request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil invalidate request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::invalidate(state.get_ref(), body).await {
        Ok(()) => {
            tracing::debug!("yggdrasil invalidate request completed");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/signout",
    tag = "yggdrasil",
    operation_id = "yggdrasil_signout",
    request_body = YggdrasilSignoutReq,
    responses(
        (status = 204, description = "All tokens for the account were revoked"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid credentials", body = YggdrasilErrorBody),
        (status = 429, description = "Per-IP rate limit, per-username rate limit or login failure backoff", body = YggdrasilErrorBody),
    ),
)]
/// Revokes all Yggdrasil tokens for an account using name and password instead
/// of a token (`authserver/signout`); per-IP limited (route middleware), then
/// per-username rate limited, then checked by the credential verifier.
pub async fn signout(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilSignoutReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        username_len = body.username.len(),
        "received yggdrasil signout request"
    );
    // A name that does not parse reaches no account: the credential verifier
    // refuses it before any lookup or hash, so it needs no bucket, and the
    // per-IP limit bounds such requests.
    if let Some(identifier) = credentials::parse_identifier(&body.username)
        && let Some(rejection) = state
            .yggdrasil_rate_limiter()
            .check_signout(&identifier)
            .await
    {
        tracing::warn!(
            username_hash = %aster_forge_crypto::sha256_hex(identifier.canonical().as_bytes()),
            retry_after_seconds = rejection.retry_after_seconds(),
            "yggdrasil signout request rate limited"
        );
        return rejection.into_response();
    }
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil signout request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::signout(state.get_ref(), &body.username, &body.password, &req).await {
        Ok(CredentialCheck::Completed(())) => {
            tracing::debug!("yggdrasil signout request completed");
            HttpResponse::NoContent().finish()
        }
        Ok(CredentialCheck::BackingOff {
            retry_after_seconds,
        }) => crate::api::middleware::yggdrasil_rate_limit::too_many_requests_response(
            retry_after_seconds,
        ),
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/api/profiles/minecraft",
    tag = "yggdrasil",
    operation_id = "yggdrasil_profiles_by_names",
    request_body = Vec<String>,
    responses(
        (status = 200, description = "Profiles matching the requested Minecraft names", body = Vec<aster_yggdrasil_protocol::YggdrasilProfile>),
        (status = 400, description = "Invalid profile name or too many names", body = YggdrasilErrorBody),
    ),
)]
/// Resolves a batch of Minecraft profile names to their Yggdrasil profiles
/// (`api/profiles/minecraft`), rejecting invalid or oversized batches.
pub async fn profiles_by_names(
    state: web::Data<AppState>,
    body: web::Json<Vec<String>>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        requested_count = body.len(),
        "received yggdrasil profiles by names request"
    );
    if body
        .iter()
        .any(|name| crate::api::dto::validation::validate_minecraft_profile_name(name).is_err())
    {
        tracing::debug!("yggdrasil profiles by names request validation failed");
        return yggdrasil_error_response(YggdrasilError::new(YggdrasilErrorKind::BadRequest));
    }
    match session_flow::profiles_by_names(state.get_ref(), &body).await {
        Ok(response) => {
            tracing::debug!(
                returned_count = response.len(),
                "yggdrasil profiles by names request completed"
            );
            HttpResponse::Ok().json(response)
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/sessionserver/session/minecraft/join",
    tag = "yggdrasil",
    operation_id = "yggdrasil_join",
    request_body = YggdrasilJoinReq,
    responses(
        (status = 204, description = "Join server record accepted"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid token or forbidden profile", body = YggdrasilErrorBody),
    ),
)]
/// Records a server join attempt for an access token and selected profile
/// (`sessionserver/join`) so a later `hasJoined` check can verify it.
pub async fn join(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilJoinReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        selected_profile_uuid = %body.selected_profile,
        server_id_hash = %aster_forge_crypto::sha256_hex(body.server_id.as_bytes()),
        "received yggdrasil join request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil join request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::join(state.get_ref(), body, &req).await {
        Ok(()) => {
            tracing::debug!("yggdrasil join request completed");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/yggdrasil/sessionserver/session/minecraft/hasJoined",
    tag = "yggdrasil",
    operation_id = "yggdrasil_has_joined",
    params(
        ("username" = String, Query, description = "Minecraft profile name"),
        ("serverId" = String, Query, description = "Server ID hash from the join request"),
        ("ip" = Option<String>, Query, description = "Optional client IP address"),
    ),
    responses(
        (status = 200, description = "Joined profile", body = aster_yggdrasil_protocol::YggdrasilProfile),
        (status = 204, description = "No matching join record"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
    ),
)]
/// Verifies a client's join for a game server (`sessionserver/hasJoined`),
/// returning the profile when a matching join record exists or 204 otherwise.
pub async fn has_joined(
    state: web::Data<AppState>,
    req: actix_web::HttpRequest,
    query: web::Query<YggdrasilHasJoinedQuery>,
) -> HttpResponse {
    let query = query.into_inner();
    tracing::debug!(
        username = %query.username,
        server_id_hash = %aster_forge_crypto::sha256_hex(query.server_id.as_bytes()),
        has_ip = query.ip.is_some(),
        "received yggdrasil hasJoined request"
    );
    if let Err(error) = validate_request(&query) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil hasJoined request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::has_joined(
        state.get_ref(),
        &query.username,
        &query.server_id,
        query.ip.as_deref(),
        AuditRequestInfo::from_request(&req),
    )
    .await
    {
        Ok(Some(profile)) => {
            tracing::debug!(
                profile_uuid = %profile.id,
                "yggdrasil hasJoined request matched profile"
            );
            HttpResponse::Ok().json(profile)
        }
        Ok(None) => {
            tracing::debug!("yggdrasil hasJoined request did not match a join record");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/yggdrasil/sessionserver/session/minecraft/profile/{uuid}",
    tag = "yggdrasil",
    operation_id = "yggdrasil_profile_by_uuid",
    params(
        ("uuid" = String, Path, description = "Unsigned Minecraft profile UUID"),
        ("unsigned" = Option<bool>, Query, description = "Whether to omit texture signatures"),
    ),
    responses(
        (status = 200, description = "Minecraft profile", body = aster_yggdrasil_protocol::YggdrasilProfile),
        (status = 204, description = "Profile not found"),
        (status = 400, description = "Invalid UUID or query parameter", body = YggdrasilErrorBody),
    ),
)]
/// Returns a Minecraft profile with its texture properties by UUID
/// (`sessionserver/profile/{uuid}`), omitting signatures when `unsigned=true`
/// and answering 204 when the profile is unknown.
pub async fn profile_by_uuid(
    state: web::Data<AppState>,
    path: web::Path<String>,
    query: web::Query<YggdrasilProfileQuery>,
) -> HttpResponse {
    let uuid = path.into_inner();
    tracing::debug!(
        profile_uuid = %uuid,
        unsigned = query.unsigned,
        "received yggdrasil profile by uuid request"
    );
    if let Err(error) = crate::api::dto::validation::validate_unsigned_uuid(&uuid) {
        tracing::debug!(
            profile_uuid = %uuid,
            "yggdrasil profile by uuid path validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message.unwrap_or_default(),
        ));
    }
    let query = query.into_inner();
    if let Err(error) = validate_request(&query) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil profile by uuid query validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::profile_by_uuid(state.get_ref(), &uuid, query.unsigned.unwrap_or(true))
        .await
    {
        Ok(Some(profile)) => {
            tracing::debug!(
                profile_uuid = %profile.id,
                property_count = profile.properties.as_ref().map(Vec::len).unwrap_or(0),
                "yggdrasil profile by uuid request completed"
            );
            HttpResponse::Ok().json(profile)
        }
        Ok(None) => {
            tracing::debug!(profile_uuid = %uuid, "yggdrasil profile by uuid request not found");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

fn yggdrasil_error_response(error: YggdrasilError) -> HttpResponse {
    let status = error.status_code();
    if status == actix_web::http::StatusCode::NO_CONTENT {
        return HttpResponse::NoContent().finish();
    }
    if status.is_server_error() {
        tracing::error!(kind = ?error.kind(), "yggdrasil request failed");
    } else {
        tracing::warn!(kind = ?error.kind(), "yggdrasil request failed");
    }
    HttpResponse::build(status).json(YggdrasilErrorBody {
        error: error.protocol_error_name(),
        error_message: error.protocol_message(),
        cause: None,
    })
}
