//! Administrator Minecraft profile routes.

use crate::api::dto::RenameMinecraftProfileReq;
use crate::api::dto::{AdminMinecraftProfileListQuery, validation::validate_request};
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::auth::local::AuthUserInfo;
use crate::services::user::ResourceWriter;
use crate::services::user::admin as user_admin;
use crate::services::user::profile::{
    MinecraftProfileFilters, find_any_profile, list_profiles, validate_profile_uuid,
};
use crate::services::{ops::audit, texture, yggdrasil::session_flow};
use actix_web::{HttpMessage, HttpRequest, HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::IdCursor;
use aster_forge_api::{CursorPage, LimitQuery, parse_id_cursor};
use aster_forge_auth::AccountId;

#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_yggdrasil_protocol::YggdrasilProfile;

fn current_admin_user_id(req: &HttpRequest) -> Result<i64> {
    req.extensions()
        .get::<AuthUserInfo>()
        .map(|user| user.id)
        .ok_or_else(|| AsterError::internal_error("missing authenticated user in request context"))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/minecraft-profiles",
    tag = "admin",
    operation_id = "admin_list_minecraft_profiles",
    params(LimitQuery, AdminMinecraftProfileListQuery),
    responses(
        (status = 200, description = "Minecraft profiles", body = inline(ApiResponse<CursorPage<session_flow::MinecraftProfileInfo, IdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists Minecraft profiles platform-wide with user/name/uuid/keyword
/// filters and ID-cursor pagination.
pub async fn list_minecraft_profiles(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<AdminMinecraftProfileListQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let after_id = parse_id_cursor(query.after_id, "minecraft profile")?;
    let limit = page.limit_or(50, 100);
    tracing::debug!(
        limit = limit.get(),
        has_cursor = after_id.is_some(),
        user_id = query.user_id,
        has_name = query.name.is_some(),
        has_uuid = query.uuid.is_some(),
        has_query = query.query.is_some(),
        "admin listing minecraft profiles"
    );
    let filters = MinecraftProfileFilters {
        user_id: query.user_id,
        name: query.name.clone(),
        uuid: query.uuid.clone(),
        query: query.query.clone(),
    };
    let slice = list_profiles(state.get_ref(), filters, limit, after_id).await?;
    let items = slice
        .items
        .iter()
        .map(session_flow::profile_info)
        .collect::<Vec<_>>();
    tracing::debug!(
        returned = items.len(),
        total = slice.total,
        has_next_cursor = slice.next_cursor.is_some(),
        "admin listed minecraft profiles cursor page"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(CursorPage::new(
        items,
        slice.total,
        slice.limit,
        slice.next_cursor,
    ))))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/users/{user_id}/minecraft-profiles",
    tag = "admin",
    operation_id = "admin_list_user_minecraft_profiles",
    params(("user_id" = i64, Path, description = "User ID"), LimitQuery, AdminMinecraftProfileListQuery),
    responses(
        (status = 200, description = "Minecraft profiles owned by the user", body = inline(ApiResponse<CursorPage<YggdrasilProfile, IdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "User not found"),
    ),
    security(("bearer" = [])),
)]
/// Lists the Minecraft profiles owned by a specific user in Yggdrasil profile
/// summary form, with cursor pagination.
pub async fn list_user_minecraft_profiles(
    state: web::Data<AppState>,
    path: web::Path<i64>,
    page: web::Query<LimitQuery>,
    query: web::Query<AdminMinecraftProfileListQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let user_id = path.into_inner();
    let after_id = parse_id_cursor(query.after_id, "minecraft profile")?;
    let limit = page.limit_or(50, 100);
    tracing::debug!(
        user_id,
        limit = limit.get(),
        has_cursor = after_id.is_some(),
        "admin listing user minecraft profiles"
    );
    user_admin::ensure_user_exists(state.get_ref(), user_id).await?;
    let filters = MinecraftProfileFilters {
        user_id: Some(user_id),
        name: query.name.clone(),
        uuid: query.uuid.clone(),
        query: query.query.clone(),
    };
    let slice = list_profiles(state.get_ref(), filters, limit, after_id).await?;
    let profiles = slice
        .items
        .iter()
        .map(session_flow::profile_summary)
        .collect::<Vec<_>>();
    tracing::debug!(
        user_id,
        returned = profiles.len(),
        total = slice.total,
        has_next_cursor = slice.next_cursor.is_some(),
        "admin listed user minecraft profiles"
    );

    Ok(HttpResponse::Ok().json(ApiResponse::ok(CursorPage::new(
        profiles,
        slice.total,
        slice.limit,
        slice.next_cursor,
    ))))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/minecraft-profiles/{uuid}",
    tag = "admin",
    operation_id = "admin_get_minecraft_profile",
    params(("uuid" = String, Path, description = "Unsigned Minecraft profile UUID")),
    responses(
        (status = 200, description = "Minecraft profile", body = inline(ApiResponse<session_flow::MinecraftProfileInfo>)),
        (status = 400, description = "Invalid profile UUID"),
        (status = 404, description = "Profile not found"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Returns a single Minecraft profile by its unsigned UUID, including owner
/// and texture metadata.
pub async fn get_minecraft_profile(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let uuid = path.into_inner();
    tracing::debug!(profile_uuid = %uuid, "admin loading minecraft profile");
    validate_profile_uuid(&uuid)?;
    let profile = find_any_profile(state.get_ref(), &uuid).await?;
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        user_id = profile.user_id,
        "admin loaded minecraft profile"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(session_flow::profile_info(&profile))))
}

#[aster_forge_api_docs_macros::path(
    put,
    path = "/api/v1/admin/minecraft-profiles/{uuid}/name",
    tag = "admin",
    operation_id = "admin_rename_minecraft_profile",
    request_body = RenameMinecraftProfileReq,
    params(("uuid" = String, Path, description = "Unsigned Minecraft profile UUID")),
    responses(
        (status = 200, description = "Renamed Minecraft profile", body = inline(ApiResponse<session_flow::MinecraftProfileInfo>)),
        (status = 400, description = "Invalid profile UUID/name or duplicate profile"),
        (status = 404, description = "Profile not found"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Renames a Minecraft profile, temporarily invalidating Yggdrasil tokens
/// bound to it so launchers pick up the new name via refresh, and records the
/// rename in the audit log.
pub async fn rename_minecraft_profile(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
    body: web::Json<RenameMinecraftProfileReq>,
) -> Result<HttpResponse> {
    let uuid = path.into_inner();
    tracing::debug!(
        profile_uuid = %uuid,
        new_profile_name_len = body.name.len(),
        "admin renaming minecraft profile"
    );
    validate_request(&*body)?;
    validate_profile_uuid(&uuid)?;
    let staff = current_admin_user_id(&req)?;
    let profile = find_any_profile(state.get_ref(), &uuid).await?;
    let renamed = session_flow::rename_profile(
        state.get_ref(),
        ResourceWriter::Staff(AccountId::new(staff)),
        profile,
        &body.name,
    )
    .await?;

    let ctx = audit::AuditContext::from_request(&req, staff);
    crate::api::routes::profiles::log_profile_rename_audit(state.get_ref(), &ctx, &renamed).await;

    tracing::debug!(
        profile_id = renamed.profile.id,
        profile_uuid = %renamed.profile.uuid,
        user_id = renamed.profile.user_id,
        temporarily_invalidated_token_count = renamed.temporarily_invalidated_token_count,
        "admin renamed minecraft profile"
    );
    Ok(
        HttpResponse::Ok().json(ApiResponse::ok(session_flow::profile_info(
            &renamed.profile,
        ))),
    )
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/admin/minecraft-profiles/{uuid}/textures",
    tag = "admin",
    operation_id = "admin_list_minecraft_profile_textures",
    params(("uuid" = String, Path, description = "Unsigned Minecraft profile UUID")),
    responses(
        (status = 200, description = "Minecraft profile textures", body = inline(ApiResponse<Vec<texture::MinecraftTextureMetadata>>)),
        (status = 400, description = "Invalid profile UUID"),
        (status = 404, description = "Profile not found"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Lists the texture bindings attached to a Minecraft profile, with texture
/// metadata per entry.
pub async fn list_minecraft_profile_textures(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let uuid = path.into_inner();
    tracing::debug!(
        profile_uuid = %uuid,
        "admin listing minecraft profile textures"
    );
    validate_profile_uuid(&uuid)?;
    let profile = find_any_profile(state.get_ref(), &uuid).await?;
    let textures = texture::texture_metadata_for_profile(state.get_ref(), &profile).await?;
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        count = textures.len(),
        "admin listed minecraft profile textures"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(textures)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/admin/minecraft-profiles/{uuid}",
    tag = "admin",
    operation_id = "admin_delete_minecraft_profile",
    params(("uuid" = String, Path, description = "Unsigned Minecraft profile UUID")),
    responses(
        (status = 204, description = "Minecraft profile deleted"),
        (status = 400, description = "Invalid profile UUID"),
        (status = 404, description = "Profile not found"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Deletes a Minecraft profile together with its textures and revoked
/// Yggdrasil tokens, recording the deletion in the audit log.
pub async fn delete_minecraft_profile(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let uuid = path.into_inner();
    tracing::debug!(
        profile_uuid = %uuid,
        "admin deleting minecraft profile"
    );
    validate_profile_uuid(&uuid)?;
    let staff = current_admin_user_id(&req)?;
    let profile = find_any_profile(state.get_ref(), &uuid).await?;
    let Some(deleted) = session_flow::delete_profile_as_admin(
        state.get_ref(),
        AccountId::new(staff),
        profile.user_id,
        &profile.uuid,
    )
    .await?
    else {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::MinecraftProfileNotFound,
            format!("minecraft profile '{uuid}'"),
        ));
    };

    let ctx = audit::AuditContext::from_request(&req, staff);
    crate::api::routes::profiles::log_profile_delete_audit(state.get_ref(), &ctx, &deleted).await;

    tracing::debug!(
        profile_id = deleted.profile.id,
        profile_uuid = %deleted.profile.uuid,
        user_id = deleted.profile.user_id,
        deleted_texture_count = deleted.deleted_texture_count,
        revoked_token_count = deleted.revoked_token_count,
        "admin deleted minecraft profile"
    );
    Ok(HttpResponse::NoContent().finish())
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/admin/minecraft-profiles/{uuid}/textures/{texture_type}",
    tag = "admin",
    operation_id = "admin_delete_minecraft_profile_texture",
    params(
        ("uuid" = String, Path, description = "Unsigned Minecraft profile UUID"),
        ("texture_type" = String, Path, description = "Texture type: skin or cape"),
    ),
    responses(
        (status = 204, description = "Texture deleted or already absent"),
        (status = 400, description = "Invalid request"),
        (status = 404, description = "Profile not found"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Removes one texture type (skin or cape) from a Minecraft profile;
/// succeeds with 204 even when the profile has no such texture.
pub async fn delete_minecraft_profile_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<(String, String)>,
) -> Result<HttpResponse> {
    let (uuid, texture_type_raw) = path.into_inner();
    tracing::debug!(
        profile_uuid = %uuid,
        texture_type_raw = %texture_type_raw,
        "admin deleting minecraft profile texture"
    );
    validate_profile_uuid(&uuid)?;
    let texture_type = match texture::parse_texture_type(&texture_type_raw) {
        Ok(texture_type) => texture_type,
        Err(error) => {
            tracing::debug!(
                profile_uuid = %uuid,
                texture_type_raw = %texture_type_raw,
                "admin minecraft profile texture delete rejected invalid texture type"
            );
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::MinecraftTextureInvalidType,
                error.protocol_message(),
            ));
        }
    };
    let staff = current_admin_user_id(&req)?;
    let profile = find_any_profile(state.get_ref(), &uuid).await?;
    let Some(deleted) = texture::delete_texture_for_profile_unchecked(
        state.get_ref(),
        AccountId::new(staff),
        &profile,
        texture_type,
    )
    .await
    .map_err(staff_texture_error)?
    else {
        tracing::debug!(
            profile_id = profile.id,
            texture_type = ?texture_type,
            "admin minecraft profile texture delete found no texture"
        );
        return Ok(HttpResponse::NoContent().finish());
    };

    let ctx = audit::AuditContext::from_request(&req, current_admin_user_id(&req)?);
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::MinecraftTextureDelete,
        audit::AuditEntityType::MinecraftTexture,
        Some(deleted.texture.binding.id),
        Some(&deleted.profile.name),
        || {
            audit::details(audit::MinecraftTextureAuditDetails {
                profile_uuid: &deleted.profile.uuid,
                profile_name: &deleted.profile.name,
                texture_type,
                texture_hash: Some(&deleted.texture.texture.hash),
                texture_model: Some(deleted.texture.texture.texture_model),
                width: Some(deleted.texture.texture.width),
                height: Some(deleted.texture.texture.height),
                file_size: Some(deleted.texture.texture.file_size),
                library_status: None,
                review_note: None,
            })
        },
    )
    .await;

    tracing::debug!(
        profile_id = deleted.profile.id,
        profile_uuid = %deleted.profile.uuid,
        profile_texture_id = deleted.texture.binding.id,
        texture_type = ?texture_type,
        "admin deleted minecraft profile texture"
    );
    Ok(HttpResponse::NoContent().finish())
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/admin/minecraft-textures/{hash}",
    tag = "admin",
    operation_id = "admin_delete_minecraft_textures_by_hash",
    params(("hash" = String, Path, description = "Texture SHA-256 hash")),
    responses(
        (status = 204, description = "Textures deleted or already absent"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    security(("bearer" = [])),
)]
/// Deletes every profile texture binding that references the given content
/// hash, writing one audit entry per removed binding.
pub async fn delete_minecraft_textures_by_hash(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let hash = path.into_inner();
    tracing::debug!(hash, "admin deleting minecraft textures by hash");
    let staff = current_admin_user_id(&req)?;
    let deleted = texture::delete_textures_by_hash(state.get_ref(), AccountId::new(staff), &hash)
        .await
        .inspect_err(|error| tracing::warn!(?error, hash, "admin hash texture delete failed"))
        .map_err(staff_texture_error)?;
    let ctx = audit::AuditContext::from_request(&req, staff);
    let deleted_count = deleted.len();
    for item in deleted {
        audit::log_with_details(
            state.get_ref(),
            &ctx,
            audit::AuditAction::MinecraftTextureDelete,
            audit::AuditEntityType::MinecraftTexture,
            Some(item.texture.binding.id),
            Some(&item.profile.name),
            || {
                audit::details(audit::MinecraftTextureAuditDetails {
                    profile_uuid: &item.profile.uuid,
                    profile_name: &item.profile.name,
                    texture_type: item.texture.binding.texture_type,
                    texture_hash: Some(&item.texture.texture.hash),
                    texture_model: Some(item.texture.texture.texture_model),
                    width: Some(item.texture.texture.width),
                    height: Some(item.texture.texture.height),
                    file_size: Some(item.texture.texture.file_size),
                    library_status: None,
                    review_note: None,
                })
            },
        )
        .await;
    }
    tracing::debug!(
        hash,
        deleted_count,
        "admin deleted minecraft textures by hash"
    );
    Ok(HttpResponse::NoContent().finish())
}

/// A texture deletion's error as the admin API answers it: `403` when the owner is not the
/// signed-in staff's to manage, a generic `500` otherwise.
fn staff_texture_error(error: texture::TextureError) -> AsterError {
    match error.kind() {
        texture::TextureErrorKind::ForbiddenProfile => error.into_internal_error(),
        texture::TextureErrorKind::InvalidTextureType
        | texture::TextureErrorKind::UploadDisabled
        | texture::TextureErrorKind::UserBanForbidden
        | texture::TextureErrorKind::InvalidToken
        | texture::TextureErrorKind::NotFound
        | texture::TextureErrorKind::InvalidContentType
        | texture::TextureErrorKind::MissingFile
        | texture::TextureErrorKind::InvalidPng
        | texture::TextureErrorKind::InvalidDimensions
        | texture::TextureErrorKind::InvalidDisplayName
        | texture::TextureErrorKind::LibraryWithdrawn
        | texture::TextureErrorKind::LimitExceeded
        | texture::TextureErrorKind::Storage
        | texture::TextureErrorKind::Internal => {
            AsterError::internal_error(error.protocol_message())
        }
    }
}
