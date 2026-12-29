//! Texture library submission endpoints on wardrobe textures: the tag
//! dictionary backing wardrobe filters, submitting a texture for library
//! review, and withdrawing a pending submission.

use crate::api::dto::validate_request;
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::auth::local::AuthUserInfo;
use crate::services::{ops::audit, texture};
use actix_web::{HttpRequest, HttpResponse, web};
use aster_forge_api::{LimitQuery, parse_sort_order_name_id_cursor};
use serde::Deserialize;
use validator::Validate;

#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, SortOrderNameIdCursor};

const DEFAULT_TEXTURE_TAG_PAGE_SIZE: u64 = 30;

#[derive(Debug, Clone, Default, Deserialize, Validate)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Query parameters for listing administrator-managed texture library tags.
pub struct TextureLibraryTagListQuery {
    /// Case-insensitive substring matched against tag names.
    #[validate(length(
        max = 96,
        code = "validation.query_too_long",
        message = "keyword must not exceed 96 characters"
    ))]
    pub keyword: Option<String>,
    /// Sort order value of the last tag on the previous page, for cursor pagination.
    pub after_sort_order: Option<i32>,
    /// Name of the last tag on the previous page, paired with `after_sort_order`.
    pub after_name: Option<String>,
    /// ID of the last tag on the previous page, completing the sort-order cursor.
    pub after_id: Option<i64>,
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
