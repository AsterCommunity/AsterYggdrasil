//! Public texture library entries: one row per texture that has ever joined
//! the library. `status = Published` means publicly visible; `Withdrawn`
//! records an admin unpublish or report takedown. Absence of a row means the
//! texture is private and never joined.

use std::collections::HashMap;

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::texture_library_entry;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryEntryStatus;
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Statement,
};

/// The `texture_id IN (SELECT ...)` subquery for library-published textures.
pub fn published_subquery(db: &impl ConnectionTrait) -> Statement {
    Statement::from_string(
        db.get_database_backend(),
        "SELECT texture_id FROM texture_library_entries WHERE status = 'published'",
    )
}

/// The `texture_id IN (SELECT ...)` subquery for entries with a status.
pub fn status_subquery(
    db: &impl ConnectionTrait,
    status: MinecraftTextureLibraryEntryStatus,
) -> Statement {
    Statement::from_string(
        db.get_database_backend(),
        format!(
            "SELECT texture_id FROM texture_library_entries WHERE status = '{}'",
            status.as_str()
        ),
    )
}

/// Batch-loads library entries by texture id, keyed by texture id.
pub async fn list_for_texture_ids<C: ConnectionTrait>(
    db: &C,
    texture_ids: &[i64],
) -> Result<HashMap<i64, texture_library_entry::Model>> {
    if texture_ids.is_empty() {
        return Ok(HashMap::new());
    }
    texture_library_entry::Entity::find()
        .filter(texture_library_entry::Column::TextureId.is_in(texture_ids.iter().copied()))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|entries| {
            entries
                .into_iter()
                .map(|entry| (entry.texture_id, entry))
                .collect()
        })
}

/// Loads an entry by texture id.
pub async fn find_by_texture<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<texture_library_entry::Model>> {
    texture_library_entry::Entity::find()
        .filter(texture_library_entry::Column::TextureId.eq(texture_id))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Upserts the entry for a (re)submission: re-submissions after rejection or
/// withdrawal reuse the row and restart the moderation cycle.
pub async fn upsert_submission<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
    status: MinecraftTextureLibraryEntryStatus,
    submitted_at: DateTime<Utc>,
) -> Result<texture_library_entry::Model> {
    if let Some(existing) = find_by_texture(db, texture_id).await? {
        let mut existing: texture_library_entry::ActiveModel = existing.into();
        existing.status = sea_orm::Set(status);
        existing.submitted_at = sea_orm::Set(Some(submitted_at));
        existing.reviewed_at = sea_orm::Set(None);
        existing.reviewer_user_id = sea_orm::Set(None);
        existing.review_note = sea_orm::Set(None);
        existing.updated_at = sea_orm::Set(submitted_at);
        return existing
            .update(db)
            .await
            .map_aster_err(AsterError::database_operation);
    }
    texture_library_entry::ActiveModel {
        texture_id: sea_orm::Set(texture_id),
        status: sea_orm::Set(status),
        submitted_at: sea_orm::Set(Some(submitted_at)),
        reviewed_at: sea_orm::Set(None),
        reviewer_user_id: sea_orm::Set(None),
        review_note: sea_orm::Set(None),
        created_at: sea_orm::Set(submitted_at),
        updated_at: sea_orm::Set(submitted_at),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Applies an admin review decision to the entry. Returns `false` when the
/// texture has no entry (e.g. the owner withdrew it while the review was in
/// flight), so callers can surface a state conflict instead of a false
/// success.
pub async fn update_review<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
    status: MinecraftTextureLibraryEntryStatus,
    reviewed_at: DateTime<Utc>,
    reviewer_user_id: Option<i64>,
    review_note: Option<&str>,
) -> Result<bool> {
    let Some(entry) = find_by_texture(db, texture_id).await? else {
        return Ok(false);
    };
    let mut entry: texture_library_entry::ActiveModel = entry.into();
    entry.status = sea_orm::Set(status);
    entry.reviewed_at = sea_orm::Set(Some(reviewed_at));
    entry.reviewer_user_id = sea_orm::Set(reviewer_user_id);
    entry.review_note = sea_orm::Set(review_note.map(str::to_string));
    entry.updated_at = sea_orm::Set(reviewed_at);
    entry
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(true)
}

/// Removes an entry entirely: the texture returns to the never-submitted
/// state (used when a wardrobe texture goes fully private).
pub async fn delete_for_texture<C: ConnectionTrait>(db: &C, texture_id: i64) -> Result<()> {
    texture_library_entry::Entity::delete_many()
        .filter(texture_library_entry::Column::TextureId.eq(texture_id))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}
