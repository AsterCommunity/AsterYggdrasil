//! Yggdrasil profile lookup by player name endpoints.

use super::yggdrasil_error_response;
use crate::runtime::AppState;
use crate::services::yggdrasil::session_flow::{self, YggdrasilError, YggdrasilErrorKind};
use actix_web::{HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_yggdrasil_protocol::YggdrasilErrorBody;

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
    get,
    path = "/api/yggdrasil/api/users/profiles/minecraft/{name}",
    tag = "yggdrasil",
    operation_id = "yggdrasil_profile_by_name",
    params(
        ("name" = String, Path, description = "Minecraft profile name"),
    ),
    responses(
        (status = 200, description = "Profile matching the requested Minecraft name", body = aster_yggdrasil_protocol::YggdrasilProfile),
        (status = 400, description = "Invalid profile name", body = YggdrasilErrorBody),
        (status = 404, description = "No live profile carries the requested name"),
    ),
)]
/// Resolves one Minecraft profile name to its profile
/// (`api/users/profiles/minecraft/{name}`, the 26.x launcher's single-name
/// lookup): the length-one form of [`profiles_by_names`], answering a bare
/// 404 when no live profile carries the name — the client treats any
/// non-200 as "no such profile".
pub async fn profile_by_name(state: web::Data<AppState>, path: web::Path<String>) -> HttpResponse {
    let name = path.into_inner();
    tracing::debug!(
        profile_name_len = name.len(),
        "received yggdrasil profile by name request"
    );
    if crate::api::dto::validation::validate_minecraft_profile_name(&name).is_err() {
        tracing::debug!("yggdrasil profile by name request validation failed");
        return yggdrasil_error_response(YggdrasilError::new(YggdrasilErrorKind::BadRequest));
    }
    match session_flow::profiles_by_names(state.get_ref(), &[name]).await {
        Ok(summaries) => match summaries.into_iter().next() {
            Some(profile) => {
                tracing::debug!(
                    profile_uuid = %profile.id,
                    "yggdrasil profile by name request completed"
                );
                HttpResponse::Ok().json(profile)
            }
            None => {
                tracing::debug!("yggdrasil profile by name request did not match a profile");
                HttpResponse::NotFound().finish()
            }
        },
        Err(error) => yggdrasil_error_response(error),
    }
}
