//! Current-user Minecraft wardrobe texture routes.

use crate::api::middleware::rate_limit::IpRateLimits;
use actix_multipart::Multipart;
use actix_web::{HttpRequest, HttpResponse, web};
use chrono::{DateTime, Utc};
use futures::StreamExt;
use serde::{Deserialize, Deserializer};
use validator::Validate;

use crate::api::dto::textures::{ReplaceWardrobeTextureTagsReq, UpdateWardrobeTextureReq};
use crate::api::dto::validate_request;
use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::texture::WardrobeTextureListFilter;
use crate::services::{auth::local, ops::audit, texture, user};
use aster_forge_api::{LimitQuery, parse_sort_order_name_id_cursor};
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
    yggdrasil::MinecraftTextureVisibility, yggdrasil::TextureTagSearchMethod,
};

#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, SortOrderNameIdCursor};

const TEXTURE_TAG_FILTER_LIMIT: usize = 16;
const DEFAULT_TEXTURE_TAG_PAGE_SIZE: u64 = 30;

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Query parameters for listing the current user's wardrobe textures with cursor pagination.
pub struct WardrobeTextureListQuery {
    /// Text search over the texture's display name, tag names, and uploader's
    /// username and display name, matched as one case-insensitive substring.
    /// When set, results are ordered by relevance (display name, then tag,
    /// then uploader match), then newest first; blank means no search.
    #[validate(length(max = 96, message = "q must not exceed 96 characters"))]
    pub q: Option<String>,
    /// Substring matched against the texture's display name, hash, or MIME type.
    #[validate(length(max = 96, message = "keyword must not exceed 96 characters"))]
    pub keyword: Option<String>,
    /// Restricts results to one texture type (skin or cape).
    pub texture_type: Option<MinecraftTextureType>,
    /// Comma-separated texture tag IDs to filter by; at most 16 positive IDs.
    #[serde(default, deserialize_with = "deserialize_tag_id_sequence")]
    #[validate(length(max = 16, message = "tag_ids must not contain more than 16 items"))]
    pub tag_ids: Vec<i64>,
    /// Whether a texture must carry all of the given tags or any of them; defaults to all.
    #[serde(default)]
    pub tag_search_method: TextureTagSearchMethod,
    /// Updated-at timestamp of the last item on the previous page.
    pub after_updated_at: Option<DateTime<Utc>>,
    /// ID of the last item on the previous page, paired with `after_updated_at` as the cursor.
    pub after_id: Option<i64>,
    /// Relevance rank of the last item on the previous page (`next_cursor.rank`);
    /// required with `q` when paginating, rejected without it.
    pub after_rank: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Query parameters for listing administrator-managed texture library tags.
pub struct TextureLibraryTagListQuery {
    /// Case-insensitive substring matched against tag names.
    #[validate(length(max = 96, message = "keyword must not exceed 96 characters"))]
    pub keyword: Option<String>,
    /// Sort order value of the last tag on the previous page, for cursor pagination.
    pub after_sort_order: Option<i32>,
    /// Name of the last tag on the previous page, paired with `after_sort_order`.
    pub after_name: Option<String>,
    /// ID of the last tag on the previous page, completing the sort-order cursor.
    pub after_id: Option<i64>,
}

fn deserialize_tag_id_sequence<'de, D>(deserializer: D) -> std::result::Result<Vec<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    raw.split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value.parse::<i64>().map_err(|_| {
                serde::de::Error::custom("tag_ids must be a comma-separated integer sequence")
            })
        })
        .collect()
}

/// Registers the authenticated `/wardrobe` scope where the logged-in user manages
/// their own skins and capes, their tags, and their texture library submissions.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/wardrobe")
            .wrap(rate_limits.api())
            .route("/tags", web::get().to(list_texture_library_tags))
            .route("/textures", web::get().to(list_wardrobe_textures))
            .route(
                "/textures/{texture_type}",
                web::post().to(upload_wardrobe_texture),
            )
            .route(
                "/textures/{texture_id}",
                web::patch().to(update_wardrobe_texture),
            )
            .route(
                "/textures/{texture_id}/tags",
                web::put().to(replace_wardrobe_texture_tags),
            )
            .route(
                "/textures/{texture_id}/library-submission",
                web::post().to(submit_texture_library_review),
            )
            .route(
                "/textures/{texture_id}/library-submission",
                web::delete().to(withdraw_texture_library_submission),
            )
            .route(
                "/textures/{texture_id}",
                web::delete().to(delete_wardrobe_texture),
            ),
    );
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/wardrobe/textures",
    tag = "profiles",
    operation_id = "list_current_user_wardrobe_textures",
    params(LimitQuery, WardrobeTextureListQuery),
    responses(
        (status = 200, description = "Current user's wardrobe textures", body = inline(ApiResponse<CursorPage<texture::MinecraftWardrobeTextureMetadata, texture::TextureListCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists the current user's wardrobe textures with cursor pagination and optional
/// texture type, tag, keyword filters and text search `q` (relevance-ranked).
pub async fn list_wardrobe_textures(
    state: web::Data<AppState>,
    req: HttpRequest,
    page: web::Query<LimitQuery>,
    query: web::Query<WardrobeTextureListQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let limit = page.limit_or(50, 100);
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let cursor = texture::TextureListCursor::parse_after(
        search.is_some(),
        query.after_updated_at,
        query.after_id,
        query.after_rank,
    )?;
    let texture_type = query.texture_type;
    let tag_ids = normalize_tag_filter_ids(&query.tag_ids)?;
    let keyword = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    tracing::debug!(
        user_id = user.id(),
        limit = limit.get(),
        has_cursor = cursor.is_some(),
        texture_type = ?texture_type,
        tag_count = tag_ids.len(),
        tag_search_method = query.tag_search_method.as_str(),
        has_keyword = keyword.is_some(),
        "listing current user wardrobe textures"
    );
    let filter = WardrobeTextureListFilter {
        texture_type,
        tag_ids,
        tag_search_method: query.tag_search_method,
        keyword,
        search,
    };
    let page =
        texture::list_wardrobe_textures_cursor(state.get_ref(), user.id(), limit, cursor, filter)
            .await?;
    tracing::debug!(
        user_id = user.id(),
        returned = page.items.len(),
        total = page.total,
        has_next_cursor = page.next_cursor.is_some(),
        "listed current user wardrobe textures cursor page"
    );
    Ok(HttpResponse::Ok().json(ApiResponse::ok(page)))
}

fn normalize_tag_filter_ids(tag_ids: &[i64]) -> Result<Vec<i64>> {
    if tag_ids.len() > TEXTURE_TAG_FILTER_LIMIT {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::ValidationFailed,
            "tag_ids must not contain more than 16 items",
        ));
    }

    let mut normalized = Vec::with_capacity(tag_ids.len());
    for tag_id in tag_ids {
        if *tag_id <= 0 {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::ValidationFailed,
                "tag_ids must contain positive integers",
            ));
        }
        if !normalized.contains(tag_id) {
            normalized.push(*tag_id);
        }
    }
    Ok(normalized)
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/wardrobe/tags",
    tag = "profiles",
    operation_id = "list_current_user_texture_library_tags",
    params(LimitQuery, TextureLibraryTagListQuery),
    responses(
        (status = 200, description = "Administrator-managed texture library tags", body = inline(ApiResponse<CursorPage<texture::MinecraftTextureTagInfo, SortOrderNameIdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists the administrator-managed texture library tags so users can discover
/// available labels before tagging their wardrobe textures.
pub async fn list_texture_library_tags(
    state: web::Data<AppState>,
    req: HttpRequest,
    page: web::Query<LimitQuery>,
    query: web::Query<TextureLibraryTagListQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let limit = page.limit_or(DEFAULT_TEXTURE_TAG_PAGE_SIZE, 100);
    let after = parse_sort_order_name_id_cursor(
        query.after_sort_order,
        query.after_name.clone(),
        query.after_id,
        "texture tag",
    )?;
    let keyword = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    tracing::debug!(
        user_id = user.id(),
        limit = limit.get(),
        has_cursor = after.is_some(),
        has_keyword = keyword.is_some(),
        "listing administrator-managed texture library tags"
    );
    let page = texture::list_texture_library_tags_paginated(state.get_ref(), limit, after, keyword)
        .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(page)))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/wardrobe/textures/{texture_id}",
    tag = "profiles",
    operation_id = "update_current_user_wardrobe_texture",
    request_body = UpdateWardrobeTextureReq,
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 200, description = "Updated wardrobe texture", body = inline(ApiResponse<texture::MinecraftWardrobeTextureMetadata>)),
        (status = 400, description = "Invalid texture metadata"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Updates metadata (display name, skin model, visibility) of one wardrobe texture
/// owned by the current user.
pub async fn update_wardrobe_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<UpdateWardrobeTextureReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let texture_id = path.into_inner();
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    tracing::debug!(
        user_id = user.id(),
        texture_id,
        display_name_present = body.display_name.is_present(),
        texture_model = ?body.texture_model,
        visibility_present = body.visibility.is_some(),
        "updating current user wardrobe texture metadata"
    );
    let texture = texture::update_wardrobe_texture_metadata(
        state.get_ref(),
        user.id(),
        texture_id,
        body.display_name.clone(),
        body.texture_model,
        body.visibility,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    put,
    path = "/api/v1/wardrobe/textures/{texture_id}/tags",
    tag = "profiles",
    operation_id = "replace_current_user_wardrobe_texture_tags",
    request_body = ReplaceWardrobeTextureTagsReq,
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 200, description = "Updated wardrobe texture tags", body = inline(ApiResponse<texture::MinecraftWardrobeTextureMetadata>)),
        (status = 400, description = "Invalid tag list"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture or tag not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Replaces the full tag set on one of the current user's wardrobe textures.
pub async fn replace_wardrobe_texture_tags(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Json<ReplaceWardrobeTextureTagsReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let texture_id = path.into_inner();
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    tracing::debug!(
        user_id = user.id(),
        texture_id,
        tag_count = body.tag_ids.len(),
        "replacing current user wardrobe texture tags"
    );
    let texture = texture::replace_wardrobe_texture_tags(
        state.get_ref(),
        user.id(),
        texture_id,
        &body.tag_ids,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/wardrobe/textures/{texture_id}/library-submission",
    tag = "profiles",
    operation_id = "submit_current_user_texture_library_review",
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 200, description = "Submitted or published wardrobe texture", body = inline(ApiResponse<texture::MinecraftWardrobeTextureMetadata>)),
        (status = 400, description = "Invalid texture state"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Submits one of the user's wardrobe textures for texture library review, moving it
/// into the pending state (or publishing directly when review is not required), and
/// records a submit audit event.
pub async fn submit_texture_library_review(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let texture =
        texture::submit_texture_library_review(state.get_ref(), user.id(), texture_id).await?;
    let ctx = audit::AuditContext::from_request(&req, user.id());
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::MinecraftTextureLibrarySubmit,
        audit::AuditEntityType::MinecraftTexture,
        Some(texture.id),
        Some(&texture.name),
        || {
            audit::details(audit::MinecraftTextureAuditDetails {
                profile_uuid: "",
                profile_name: "",
                texture_type: texture.texture_type,
                texture_hash: Some(&texture.hash),
                texture_model: Some(texture.texture_model),
                width: Some(texture.width),
                height: Some(texture.height),
                file_size: Some(texture.file_size),
                library_status: Some(texture.library_status),
                review_note: texture.library_review_note.as_deref(),
            })
        },
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/wardrobe/textures/{texture_id}/library-submission",
    tag = "profiles",
    operation_id = "withdraw_current_user_texture_library_submission",
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 200, description = "Withdrawn wardrobe texture library submission", body = inline(ApiResponse<texture::MinecraftWardrobeTextureMetadata>)),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Withdraws one of the user's pending texture library submissions, returning the
/// texture to private, and records a withdraw audit event.
pub async fn withdraw_texture_library_submission(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    let texture =
        texture::withdraw_texture_library_submission(state.get_ref(), user.id(), texture_id)
            .await?;
    let ctx = audit::AuditContext::from_request(&req, user.id());
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::MinecraftTextureLibraryWithdraw,
        audit::AuditEntityType::MinecraftTexture,
        Some(texture.id),
        Some(&texture.name),
        || {
            audit::details(audit::MinecraftTextureAuditDetails {
                profile_uuid: "",
                profile_name: "",
                texture_type: texture.texture_type,
                texture_hash: Some(&texture.hash),
                texture_model: Some(texture.texture_model),
                width: Some(texture.width),
                height: Some(texture.height),
                file_size: Some(texture.file_size),
                library_status: Some(texture.library_status),
                review_note: texture.library_review_note.as_deref(),
            })
        },
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/wardrobe/textures/{texture_type}",
    tag = "profiles",
    operation_id = "upload_current_user_wardrobe_texture",
    request_body(
        content = String,
        content_type = "multipart/form-data",
        description = "Multipart form with PNG file field and optional model field"
    ),
    params(("texture_type" = String, Path, description = "Texture type: skin or cape")),
    responses(
        (status = 200, description = "Wardrobe texture uploaded", body = inline(ApiResponse<texture::MinecraftWardrobeTextureMetadata>)),
        (status = 400, description = "Invalid upload or texture"),
        (status = 401, description = "Unauthorized"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Uploads a PNG skin or cape into the current user's wardrobe from a multipart form.
/// Enforces the texture-upload ban scope and runtime upload policy, stores the texture
/// by content hash, and records an upload audit event.
pub async fn upload_wardrobe_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
    payload: Multipart,
) -> Result<HttpResponse> {
    let texture_type_raw = path.into_inner();
    tracing::debug!(
        texture_type_raw = %texture_type_raw,
        "received wardrobe texture upload request"
    );
    let texture_type = parse_texture_type(&texture_type_raw)?;
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    tracing::debug!(
        user_id = user.id(),
        texture_type = ?texture_type,
        "receiving wardrobe texture upload"
    );
    user::ban::ensure_user_not_banned(state.get_ref(), user.id(), capability::texture::UPLOAD)
        .await?;
    let upload = receive_texture_upload(&state, payload, texture_type)
        .await
        .map_err(texture_error_to_api_error)?;
    let stored = texture::store_wardrobe_texture(
        state.get_ref(),
        user.id(),
        texture_type,
        upload.texture_model,
        upload.visibility,
        upload.display_name.as_deref(),
        upload.file_path.clone(),
    )
    .await
    .map_err(texture_error_to_api_error);
    cleanup_upload_file(&upload.file_path).await;
    let stored = stored?;
    // The label was normalized and persisted inside the store transaction;
    // the response is projected after that commit.
    let response_texture =
        texture::wardrobe_texture_metadata_from_writer(state.get_ref(), &stored.texture).await?;
    tracing::debug!(
        user_id = user.id(),
        texture_id = stored.texture.id,
        texture_type = ?stored.texture.texture_type,
        hash = %stored.texture.hash,
        "wardrobe texture upload completed"
    );

    let ctx = audit::AuditContext::from_request(&req, user.id());
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::MinecraftTextureUpload,
        audit::AuditEntityType::MinecraftTexture,
        Some(stored.texture.id),
        None,
        || {
            audit::details(audit::MinecraftTextureAuditDetails {
                profile_uuid: "",
                profile_name: "",
                texture_type: stored.texture.texture_type,
                texture_hash: Some(&stored.texture.hash),
                texture_model: Some(stored.texture.texture_model),
                width: Some(stored.texture.width),
                height: Some(stored.texture.height),
                file_size: Some(stored.texture.file_size),
                library_status: None,
                review_note: None,
            })
        },
    )
    .await;

    Ok(HttpResponse::Ok().json(ApiResponse::ok(response_texture)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/wardrobe/textures/{texture_id}",
    tag = "profiles",
    operation_id = "delete_current_user_wardrobe_texture",
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 204, description = "Wardrobe texture deleted"),
        (status = 400, description = "Invalid wardrobe texture ID"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Deletes one of the current user's wardrobe textures (detaching it from profiles
/// that use it) and records a delete audit event; responds 204 on success.
pub async fn delete_wardrobe_texture(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    tracing::debug!(texture_id, "received wardrobe texture delete request");
    if texture_id <= 0 {
        tracing::debug!(
            texture_id,
            "wardrobe texture delete rejected invalid texture id"
        );
        return Err(AsterError::validation_error_code(
            AsterErrorCode::WardrobeTextureNotFound,
            "invalid wardrobe texture id",
        ));
    }
    let user = local::current_user(state.get_ref(), &req)
        .await?
        .into_user();
    tracing::debug!(
        user_id = user.id(),
        texture_id,
        "deleting current user wardrobe texture"
    );
    let deleted = texture::delete_wardrobe_texture(state.get_ref(), user.id(), texture_id)
        .await
        .map_err(texture_error_to_api_error)?;
    tracing::debug!(
        user_id = user.id(),
        texture_id = deleted.id,
        hash = %deleted.hash,
        "deleted current user wardrobe texture"
    );

    let ctx = audit::AuditContext::from_request(&req, user.id());
    audit::log_with_details(
        state.get_ref(),
        &ctx,
        audit::AuditAction::MinecraftTextureDelete,
        audit::AuditEntityType::MinecraftTexture,
        Some(deleted.id),
        None,
        || {
            audit::details(audit::MinecraftTextureAuditDetails {
                profile_uuid: "",
                profile_name: "",
                texture_type: deleted.texture_type,
                texture_hash: Some(&deleted.hash),
                texture_model: Some(deleted.texture_model),
                width: Some(deleted.width),
                height: Some(deleted.height),
                file_size: Some(deleted.file_size),
                library_status: None,
                review_note: None,
            })
        },
    )
    .await;

    Ok(HttpResponse::NoContent().finish())
}

struct ReceivedTextureUpload {
    texture_model: MinecraftTextureModel,
    visibility: MinecraftTextureVisibility,
    display_name: Option<String>,
    file_path: std::path::PathBuf,
}

async fn receive_texture_upload(
    state: &AppState,
    mut payload: Multipart,
    texture_type: MinecraftTextureType,
) -> std::result::Result<ReceivedTextureUpload, texture::TextureError> {
    let policy = state.runtime_config().yggdrasil();
    let mut texture_model = MinecraftTextureModel::Default;
    let mut visibility = MinecraftTextureVisibility::Private;
    let mut display_name = None;
    let mut file_path = None;
    let mut field_count = 0_u64;
    tracing::debug!(
        texture_type = ?texture_type,
        max_texture_upload_bytes = policy.max_texture_upload_bytes,
        "receiving wardrobe texture multipart payload"
    );

    while let Some(field) = payload.next().await {
        field_count = field_count.saturating_add(1);
        let mut field = field.map_err(|error| {
            texture::TextureError::with_detail(
                texture::TextureErrorKind::InvalidPng,
                format!("Invalid multipart payload: {error}"),
            )
        })?;
        match field.name() {
            Some("model") => {
                tracing::debug!(field_count, "reading wardrobe texture model field");
                let text = read_small_text_field(&mut field).await?;
                texture_model = texture::parse_skin_model(Some(&text))?;
                tracing::debug!(
                    field_count,
                    texture_model = ?texture_model,
                    "parsed wardrobe texture model field"
                );
            }
            Some("visibility") => {
                tracing::debug!(field_count, "reading wardrobe texture visibility field");
                let text = read_small_text_field(&mut field).await?;
                visibility =
                    MinecraftTextureVisibility::parse_form_value(&text).ok_or_else(|| {
                        texture::TextureError::with_detail(
                            texture::TextureErrorKind::InvalidDimensions,
                            "Invalid texture visibility.",
                        )
                    })?;
                tracing::debug!(
                    field_count,
                    visibility = ?visibility,
                    "parsed wardrobe texture visibility field"
                );
            }
            Some("name") | Some("display_name") => {
                tracing::debug!(field_count, "reading wardrobe texture display name field");
                display_name = Some(read_small_text_field(&mut field).await?);
            }
            Some("file") => {
                if !is_png_field(&field) {
                    tracing::debug!(
                        field_count,
                        "wardrobe texture upload rejected non-png file field"
                    );
                    return Err(texture::TextureError::new(
                        texture::TextureErrorKind::InvalidContentType,
                    ));
                }
                let path = texture_upload_temp_path(state);
                tracing::debug!(field_count, "writing wardrobe texture file field");
                texture::write_multipart_texture_field_to_file(
                    &mut field,
                    &path,
                    policy.max_texture_upload_bytes,
                )
                .await?;
                file_path = Some(path);
            }
            _ => {
                tracing::debug!(
                    field_count,
                    "draining ignored wardrobe texture multipart field"
                );
                drain_field(&mut field).await?
            }
        }
    }

    if texture_type == MinecraftTextureType::Cape {
        texture_model = MinecraftTextureModel::Default;
    }

    let Some(file_path) = file_path else {
        tracing::debug!(
            field_count,
            "wardrobe texture upload rejected because file field is missing"
        );
        return Err(texture::TextureError::new(
            texture::TextureErrorKind::MissingFile,
        ));
    };
    tracing::debug!(
        field_count,
        texture_type = ?texture_type,
        texture_model = ?texture_model,
        visibility = ?visibility,
        has_display_name = display_name.is_some(),
        "received wardrobe texture multipart payload"
    );
    Ok(ReceivedTextureUpload {
        texture_model,
        visibility,
        display_name,
        file_path,
    })
}

async fn read_small_text_field(
    field: &mut actix_multipart::Field,
) -> std::result::Result<String, texture::TextureError> {
    let bytes = field.bytes(128).await.map_err(|_| {
        texture::TextureError::with_detail(
            texture::TextureErrorKind::InvalidDimensions,
            "Multipart text field is too large.",
        )
    })?;
    let bytes = bytes.map_err(|error| {
        texture::TextureError::with_detail(
            texture::TextureErrorKind::InvalidPng,
            format!("Invalid multipart text field: {error}"),
        )
    })?;
    let text = String::from_utf8(bytes.to_vec()).map_err(|error| {
        texture::TextureError::with_detail(
            texture::TextureErrorKind::InvalidDimensions,
            format!("Multipart text field is not UTF-8: {error}"),
        )
    })?;
    tracing::debug!(
        len = text.len(),
        "read wardrobe texture text multipart field"
    );
    Ok(text)
}

async fn drain_field(
    field: &mut actix_multipart::Field,
) -> std::result::Result<(), texture::TextureError> {
    let mut chunk_count = 0_u64;
    while let Some(chunk) = field.next().await {
        chunk.map_err(|error| {
            texture::TextureError::with_detail(
                texture::TextureErrorKind::InvalidPng,
                format!("Invalid multipart field: {error}"),
            )
        })?;
        chunk_count = chunk_count.saturating_add(1);
    }
    tracing::debug!(chunk_count, "drained wardrobe texture multipart field");
    Ok(())
}

async fn cleanup_upload_file(path: &std::path::Path) {
    aster_forge_utils::fs::cleanup_temp_file(path).await;
}

fn texture_upload_temp_path(state: &AppState) -> std::path::PathBuf {
    std::path::PathBuf::from(aster_forge_utils::paths::runtime_temp_file_path(
        &state.config().server.temp_dir,
        &format!(
            "wardrobe-texture-upload-{}.png",
            uuid::Uuid::new_v4().simple()
        ),
    ))
}

fn is_png_field(field: &actix_multipart::Field) -> bool {
    field
        .content_type()
        .map(|mime| mime.type_().as_str() == "image" && mime.subtype().as_str() == "png")
        .unwrap_or(false)
}

fn parse_texture_type(value: &str) -> Result<MinecraftTextureType> {
    texture::parse_texture_type(value).map_err(|_| {
        tracing::debug!(
            texture_type_raw = value,
            "wardrobe texture request rejected invalid texture type"
        );
        AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureInvalidType,
            "invalid texture type",
        )
    })
}

fn texture_error_to_api_error(error: texture::TextureError) -> AsterError {
    match error.kind() {
        texture::TextureErrorKind::InvalidToken => AsterError::auth_unauthorized_code(
            AsterErrorCode::AuthTokenInvalid,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::ForbiddenProfile => {
            AsterError::auth_forbidden(error.protocol_message())
        }
        texture::TextureErrorKind::UploadDisabled => AsterError::auth_forbidden_code(
            AsterErrorCode::MinecraftTextureUploadDisabled,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::UserBanForbidden => AsterError::auth_forbidden_code(
            AsterErrorCode::UserBanForbidden,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::NotFound => AsterError::record_not_found_code(
            AsterErrorCode::WardrobeTextureNotFound,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::InvalidDisplayName => AsterError::validation_error_code(
            AsterErrorCode::WardrobeTextureNameInvalid,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::Storage => AsterError::internal_error_code(
            AsterErrorCode::MinecraftTextureStoreFailed,
            error.protocol_message(),
        ),
        // Database and other internal failures are not object storage failures;
        // the response stays generic and the original error is logged server-side.
        texture::TextureErrorKind::Internal => AsterError::internal_error(error.protocol_message()),
        texture::TextureErrorKind::InvalidTextureType => AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureInvalidType,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::InvalidContentType => AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureUnsupportedMime,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::MissingFile => AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureInvalidPng,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::InvalidPng => AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureInvalidPng,
            error.protocol_message(),
        ),
        texture::TextureErrorKind::InvalidDimensions => AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureInvalidDimensions,
            error.protocol_message(),
        ),
    }
}
