//! Yggdrasil sessionserver session endpoints.

use super::yggdrasil_error_response;
use crate::api::dto::validate_request;
use crate::runtime::AppState;
use crate::services::{
    ops::audit::AuditRequestInfo,
    yggdrasil::session_flow::{self, YggdrasilError, YggdrasilErrorKind},
};
use actix_web::{HttpRequest, HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_yggdrasil_protocol::YggdrasilErrorBody;
use aster_yggdrasil_protocol::{YggdrasilHasJoinedQuery, YggdrasilJoinReq, YggdrasilProfileQuery};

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
        username_len = query.username.len(),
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
            // The protocol kind carries 204 No Content: the error mapping layer's NO_CONTENT
            // branch answers the bare 204 the spec asks for.
            yggdrasil_error_response(YggdrasilError::new(YggdrasilErrorKind::ProfileNotFound))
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
    if let Err(error) = aster_yggdrasil_protocol::validation::validate_unsigned_uuid(&uuid) {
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
            // The protocol kind carries 204 No Content: the error mapping layer's NO_CONTENT
            // branch answers the bare 204 the spec asks for.
            yggdrasil_error_response(YggdrasilError::new(YggdrasilErrorKind::ProfileNotFound))
        }
        Err(error) => yggdrasil_error_response(error),
    }
}
