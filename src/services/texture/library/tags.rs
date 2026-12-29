//! Public library tag administration.

use crate::db::repository::minecraft_texture_tag_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::DatabaseRuntimeState;
use crate::services::texture::validation::{
    normalize_texture_tag_color, normalize_texture_tag_name,
};
use aster_forge_api::{CursorPage, PageLimit, SortOrderNameIdCursor};
use aster_forge_db::clock::WaitBound;

use crate::services::texture::*;

/// Lists every texture-library tag in sort order.
pub async fn list_texture_library_tags<S: DatabaseRuntimeState>(
    state: &S,
) -> Result<Vec<MinecraftTextureTagInfo>> {
    let tags = minecraft_texture_tag_repo::list(state.reader_db()).await?;
    Ok(tags.into_iter().map(texture_tag_info).collect())
}

/// Lists texture-library tags as a cursor page ordered by sort order, name,
/// and id; `keyword` filters by name.
pub async fn list_texture_library_tags_paginated<S: DatabaseRuntimeState>(
    state: &S,
    limit: PageLimit,
    after: Option<(i32, String, i64)>,
    keyword: Option<String>,
) -> Result<CursorPage<MinecraftTextureTagInfo, SortOrderNameIdCursor>> {
    let page = minecraft_texture_tag_repo::list_cursor(
        state.reader_db(),
        limit,
        after,
        minecraft_texture_tag_repo::MinecraftTextureTagListFilter { keyword },
    )
    .await?;
    Ok(CursorPage::new(
        page.items.into_iter().map(texture_tag_info).collect(),
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Creates a texture-library tag; names are normalized (trimmed, 1-64 chars)
/// and must be unique ignoring case, colors must be `#RRGGBB`.
pub async fn create_texture_library_tag<S: DatabaseRuntimeState>(
    state: &S,
    name: &str,
    color: &str,
    sort_order: Option<i32>,
) -> Result<MinecraftTextureTagInfo> {
    let (name, normalized_name) = normalize_texture_tag_name(name)?;
    let color = normalize_texture_tag_color(color)?;
    if minecraft_texture_tag_repo::find_by_normalized_name(state.reader_db(), &normalized_name)
        .await?
        .is_some()
    {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNameTaken,
            "texture library tag name already exists",
        ));
    }
    // No lock: it stamps a new row no other transaction holds.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    let tag = minecraft_texture_tag_repo::create(
        state.writer_db(),
        minecraft_texture_tag_repo::CreateMinecraftTextureTag {
            name: &name,
            normalized_name: &normalized_name,
            color: &color,
            sort_order: sort_order.unwrap_or(0),
        },
        now,
    )
    .await?;
    let info = texture_tag_info(tag);
    tracing::debug!(tag_id = info.id, "texture library tag created");
    Ok(info)
}

/// Partially updates a texture-library tag; only the supplied fields change,
/// and name uniqueness is enforced ignoring case against other tags.
pub async fn update_texture_library_tag<S: DatabaseRuntimeState>(
    state: &S,
    tag_id: i64,
    name: Option<&str>,
    color: Option<&str>,
    sort_order: Option<i32>,
) -> Result<MinecraftTextureTagInfo> {
    let tag = minecraft_texture_tag_repo::find_by_id(state.reader_db(), tag_id)
        .await?
        .ok_or_else(|| {
            tracing::debug!(
                tag_id,
                reason = "not_found",
                "texture library tag update rejected"
            );
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
                format!("texture library tag '{tag_id}'"),
            )
        })?;
    let (name, normalized_name) = match name {
        Some(name) => {
            let (name, normalized_name) = normalize_texture_tag_name(name)?;
            if let Some(existing) = minecraft_texture_tag_repo::find_by_normalized_name(
                state.reader_db(),
                &normalized_name,
            )
            .await?
                && existing.id != tag.id
            {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureLibraryTagNameTaken,
                    "texture library tag name already exists",
                ));
            }
            (Some(name.to_owned()), Some(normalized_name))
        }
        None => (None, None),
    };
    let color = color.map(normalize_texture_tag_color).transpose()?;
    // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
    let now = state
        .clock()
        .now_unlocked(WaitBound::RowLocksOf("a texture library tag transaction"))?;
    let tag = minecraft_texture_tag_repo::update(
        state.writer_db(),
        tag,
        minecraft_texture_tag_repo::UpdateMinecraftTextureTag {
            name,
            normalized_name,
            color,
            sort_order,
        },
        now,
    )
    .await?;
    let info = texture_tag_info(tag);
    tracing::debug!(tag_id = info.id, "texture library tag updated");
    Ok(info)
}

/// Deletes a texture-library tag by id; fails with not-found when the tag
/// does not exist.
pub async fn delete_texture_library_tag<S: DatabaseRuntimeState>(
    state: &S,
    tag_id: i64,
) -> Result<()> {
    if !minecraft_texture_tag_repo::delete(state.writer_db(), tag_id).await? {
        tracing::debug!(
            tag_id,
            reason = "not_found",
            "texture library tag delete rejected"
        );
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
            format!("texture library tag '{tag_id}'"),
        ));
    }
    tracing::debug!(tag_id, "texture library tag deleted");
    Ok(())
}
