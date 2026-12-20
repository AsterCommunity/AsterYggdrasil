//! Current-user Minecraft wardrobe texture routes.

use crate::api::routes::texture_images::{
    serve_texture_image, serve_texture_preview, texture_preview_accepted,
};
use actix_multipart::Multipart;
use actix_web::{HttpRequest, HttpResponse, web};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer};
use validator::Validate;

use crate::api::dto::textures::{
    CopyPublicTextureReq, ReplaceWardrobeTextureTagsReq, UpdateWardrobeTextureReq,
};
use crate::api::dto::validate_request;
use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::auth::local::AuthUserInfo;
use crate::services::texture::WardrobeTextureListFilter;
use crate::services::{ops::audit, texture, user};
use aster_forge_api::{LimitQuery, parse_sort_order_name_id_cursor};
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureType, yggdrasil::TextureTagSearchMethod,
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

/// Registers the current-user `/wardrobe` scope (under `/me`) where the
/// logged-in user manages their own skins and capes, their tags, their
/// texture library submissions, and copies of published library textures.
/// The `/me` scope carries the `JwtAuth` and `api`-tier wraps; this scope adds
/// none of its own.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/wardrobe")
            .route("/tags", web::get().to(list_library_tags_for_wardrobe))
            .route("/textures", web::get().to(list_wardrobe_textures))
            .route(
                "/textures/{texture_type}",
                web::post().to(upload_wardrobe_texture),
            )
            .route(
                "/textures/{texture_id}/image",
                web::get().to(get_wardrobe_texture_image),
            )
            .route(
                "/textures/{texture_id}/preview",
                web::get().to(get_wardrobe_texture_preview),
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
                "/textures/{texture_id}/copy",
                web::post().to(copy_public_texture),
            )
            .route(
                "/textures/{texture_id}",
                web::delete().to(delete_wardrobe_texture),
            ),
    );
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/me/wardrobe/textures",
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
    page: web::Query<LimitQuery>,
    query: web::Query<WardrobeTextureListQuery>,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let user_id = user.id;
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
        user_id,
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
        texture::list_wardrobe_textures_cursor(state.get_ref(), user_id, limit, cursor, filter)
            .await?;
    tracing::debug!(
        user_id,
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
    path = "/api/v1/me/wardrobe/tags",
    tag = "profiles",
    operation_id = "list_current_user_wardrobe_library_tags",
    params(LimitQuery, TextureLibraryTagListQuery),
    responses(
        (status = 200, description = "Administrator-managed texture library tags", body = inline(ApiResponse<CursorPage<texture::MinecraftTextureTagInfo, SortOrderNameIdCursor>>)),
        (status = 401, description = "Unauthorized"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists the administrator-managed texture library tag dictionary for wardrobe
/// filtering: the labels a user can discover and attach to their own wardrobe
/// textures. The tags themselves are the shared library tag set, not per-user
/// data; the route lives under `/me/wardrobe` because it feeds wardrobe
/// editing, and the public browsing copy of the same dictionary is
/// `GET /api/v1/pub/texture-library/tags`.
pub async fn list_library_tags_for_wardrobe(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    query: web::Query<TextureLibraryTagListQuery>,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let user_id = user.id;
    validate_request(&*query)?;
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
        user_id,
        limit = limit.get(),
        has_cursor = after.is_some(),
        has_keyword = keyword.is_some(),
        "listing texture library tag dictionary for wardrobe filtering"
    );
    let page = texture::list_texture_library_tags_paginated(state.get_ref(), limit, after, keyword)
        .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(page)))
}

#[aster_forge_api_docs_macros::path(
    patch,
    path = "/api/v1/me/wardrobe/textures/{texture_id}",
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
/// Updates metadata (display name, skin model) of one wardrobe texture owned
/// by the current user.
pub async fn update_wardrobe_texture(
    state: web::Data<AppState>,
    path: web::Path<i64>,
    body: web::Json<UpdateWardrobeTextureReq>,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let texture_id = path.into_inner();
    let user_id = user.id;
    tracing::debug!(
        user_id,
        texture_id,
        display_name_present = body.display_name.is_present(),
        texture_model = ?body.texture_model,
        "updating current user wardrobe texture metadata"
    );
    let texture = texture::update_wardrobe_texture_metadata(
        state.get_ref(),
        user_id,
        texture_id,
        body.display_name.clone(),
        body.texture_model,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    put,
    path = "/api/v1/me/wardrobe/textures/{texture_id}/tags",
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
    path: web::Path<i64>,
    body: web::Json<ReplaceWardrobeTextureTagsReq>,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let texture_id = path.into_inner();
    let user_id = user.id;
    tracing::debug!(
        user_id,
        texture_id,
        tag_count = body.tag_ids.len(),
        "replacing current user wardrobe texture tags"
    );
    let texture =
        texture::replace_wardrobe_texture_tags(state.get_ref(), user_id, texture_id, &body.tag_ids)
            .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/me/wardrobe/textures/{texture_id}/library-submission",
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
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let user_id = user.id;
    let texture_id = path.into_inner();
    let texture =
        texture::submit_texture_library_review(state.get_ref(), user_id, texture_id).await?;
    let ctx = audit::AuditContext::from_request(&req, user_id);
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
    path = "/api/v1/me/wardrobe/textures/{texture_id}/library-submission",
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
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let user_id = user.id;
    let texture_id = path.into_inner();
    let texture =
        texture::withdraw_texture_library_submission(state.get_ref(), user_id, texture_id).await?;
    let ctx = audit::AuditContext::from_request(&req, user_id);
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
    path = "/api/v1/me/wardrobe/textures/{texture_type}",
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
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let user_id = user.id;
    let texture_type_raw = path.into_inner();
    tracing::debug!(
        texture_type_raw = %texture_type_raw,
        "received wardrobe texture upload request"
    );
    let texture_type = parse_texture_type(&texture_type_raw)?;
    tracing::debug!(
        user_id,
        texture_type = ?texture_type,
        "receiving wardrobe texture upload"
    );
    user::ban::ensure_user_not_banned(state.get_ref(), user_id, capability::texture::UPLOAD)
        .await?;
    let upload = texture::receive_multipart_texture_upload(
        state.get_ref(),
        payload,
        texture_type,
        texture::TextureUploadFieldSet::Wardrobe,
    )
    .await
    .map_err(texture_error_to_api_error)?;
    let stored = texture::store_wardrobe_texture(
        state.get_ref(),
        user_id,
        texture_type,
        upload.texture_model,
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
        user_id,
        texture_id = stored.texture.id,
        texture_type = ?stored.texture.texture_type,
        hash = %stored.texture.hash,
        "wardrobe texture upload completed"
    );

    let ctx = audit::AuditContext::from_request(&req, user_id);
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
    path = "/api/v1/me/wardrobe/textures/{texture_id}",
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
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let user_id = user.id;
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
    tracing::debug!(
        user_id,
        texture_id,
        "deleting current user wardrobe texture"
    );
    let deleted = texture::delete_wardrobe_texture(state.get_ref(), user_id, texture_id)
        .await
        .map_err(texture_error_to_api_error)?;
    tracing::debug!(
        user_id,
        texture_id = deleted.id,
        hash = %deleted.hash,
        "deleted current user wardrobe texture"
    );

    let ctx = audit::AuditContext::from_request(&req, user_id);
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

async fn cleanup_upload_file(path: &std::path::Path) {
    aster_forge_utils::fs::cleanup_temp_file(path).await;
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/me/wardrobe/textures/{texture_id}/image",
    tag = "profiles",
    operation_id = "get_current_user_wardrobe_texture_image",
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 200, description = "Texture PNG bytes", content_type = "image/png"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Serves the full PNG bytes of one wardrobe texture owned by the current
/// user, whatever its visibility or library state, with conditional-request
/// support. The panel's site-scoped image endpoint: responses are private and
/// never shared-cacheable.
pub async fn get_wardrobe_texture_image(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    let image = texture::wardrobe_texture_image(state.get_ref(), user.id, texture_id).await?;
    serve_texture_image(&req, image)
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/me/wardrobe/textures/{texture_id}/preview",
    tag = "profiles",
    operation_id = "get_current_user_wardrobe_texture_preview",
    params(("texture_id" = i64, Path, description = "Wardrobe texture ID")),
    responses(
        (status = 200, description = "Cached texture preview PNG bytes", content_type = "image/png"),
        (status = 202, description = "Preview generation is queued or running; retry after the indicated delay"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Wardrobe texture not found, or the texture has no preview (capes)"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Serves the rendered preview PNG of one wardrobe texture owned by the
/// current user, whatever its visibility or library state. Answers 202 with
/// `Retry-After` while the preview render is still queued or running.
pub async fn get_wardrobe_texture_preview(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<i64>,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    match texture::wardrobe_texture_preview(state.get_ref(), user.id, texture_id).await? {
        texture::TexturePreviewLookup::Ready(preview) => serve_texture_preview(&req, preview),
        texture::TexturePreviewLookup::Accepted => Ok(texture_preview_accepted()),
    }
}

/// Copies a published library texture into the current user's wardrobe,
/// optionally renaming it; the request body may be empty to accept the
/// defaults. The wardrobe-creating action on a public library texture: the
/// source stays a public-library ID, the created row belongs to the caller
/// (the service call is unchanged by the route move).
#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/me/wardrobe/textures/{texture_id}/copy",
    tag = "profiles",
    operation_id = "copy_public_texture_library_texture_to_wardrobe",
    request_body = CopyPublicTextureReq,
    params(("texture_id" = i64, Path, description = "Public texture ID")),
    responses(
        (status = 200, description = "Copied texture in current user's wardrobe", body = inline(ApiResponse<texture::MinecraftWardrobeTextureMetadata>)),
        (status = 400, description = "Invalid copy request"),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Public texture not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
pub async fn copy_public_texture(
    state: web::Data<AppState>,
    path: web::Path<i64>,
    body: web::Bytes,
    user: web::ReqData<AuthUserInfo>,
) -> Result<HttpResponse> {
    let texture_id = path.into_inner();
    let body = if body.is_empty() {
        CopyPublicTextureReq::default()
    } else {
        serde_json::from_slice::<CopyPublicTextureReq>(&body).map_err(|_| {
            AsterError::validation_error_code(
                AsterErrorCode::RequestMalformed,
                "malformed copy texture request body",
            )
        })?
    };
    validate_request(&body)?;
    let texture = texture::copy_public_texture_to_wardrobe(
        state.get_ref(),
        user.id,
        texture_id,
        body.display_name,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(texture)))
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
        texture::TextureErrorKind::LibraryWithdrawn => AsterError::auth_forbidden_code(
            AsterErrorCode::WardrobeTextureLibraryWithdrawn,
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
