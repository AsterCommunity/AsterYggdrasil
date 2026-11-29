//! Public texture library entries: one row per texture that has ever joined
//! the library. `status = Published` means publicly visible; `Withdrawn`
//! records an admin unpublish or report takedown. Absence of a row means the
//! texture is private and never joined.

use std::collections::HashMap;

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::{minecraft_texture, texture_library_entry};
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryEntryStatus;
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, ExprTrait, QueryFilter, QuerySelect, Statement,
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

/// Loads an entry by texture id with a row lock (`SELECT ... FOR UPDATE` on
/// PostgreSQL/MySQL; a plain read on SQLite, where the single-writer model
/// provides the same serialization). Use it when the read must observe the
/// latest committed state inside a transaction — a plain read under MySQL's
/// default REPEATABLE READ keeps reusing the transaction's snapshot.
pub async fn find_by_texture_locked<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<texture_library_entry::Model>> {
    let query = texture_library_entry::Entity::find()
        .filter(texture_library_entry::Column::TextureId.eq(texture_id));
    let entry = match db.get_database_backend() {
        sea_orm::DatabaseBackend::Postgres | sea_orm::DatabaseBackend::MySql => {
            query.lock_exclusive().one(db).await
        }
        _ => query.one(db).await,
    }
    .map_aster_err(AsterError::database_operation)?;
    Ok(entry)
}

/// Upserts the entry for a (re)submission. Atomic (native ON CONFLICT), so
/// two concurrent first submissions cannot collide on the unique
/// `texture_id`. Re-submissions after rejection or withdrawal reuse the row
/// and restart the moderation cycle; `reviewed_at` is written in the same
/// statement (`Some(now)` for review-free publishes, `None` for
/// `PendingReview`). The row is re-read by the unique `texture_id`
/// afterwards — `INSERT .. ON CONFLICT .. RETURNING`/`last_insert_id` does
/// not reliably identify the updated row on MySQL.
pub async fn upsert_submission<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
    status: MinecraftTextureLibraryEntryStatus,
    submitted_at: DateTime<Utc>,
    reviewed_at: Option<DateTime<Utc>>,
) -> Result<texture_library_entry::Model> {
    use sea_orm::sea_query::OnConflict;

    texture_library_entry::Entity::insert(texture_library_entry::ActiveModel {
        texture_id: sea_orm::Set(texture_id),
        status: sea_orm::Set(status),
        submitted_at: sea_orm::Set(Some(submitted_at)),
        reviewed_at: sea_orm::Set(reviewed_at),
        reviewer_user_id: sea_orm::Set(None),
        review_note: sea_orm::Set(None),
        created_at: sea_orm::Set(submitted_at),
        updated_at: sea_orm::Set(submitted_at),
        ..Default::default()
    })
    .on_conflict(
        OnConflict::column(texture_library_entry::Column::TextureId)
            .update_columns([
                texture_library_entry::Column::Status,
                texture_library_entry::Column::SubmittedAt,
                texture_library_entry::Column::ReviewedAt,
                texture_library_entry::Column::ReviewerUserId,
                texture_library_entry::Column::ReviewNote,
                texture_library_entry::Column::UpdatedAt,
            ])
            .to_owned(),
    )
    .exec(db)
    .await
    .map_aster_err(AsterError::database_operation)?;
    find_by_texture(db, texture_id)
        .await?
        .ok_or_else(|| AsterError::internal_error(format!("library entry '{texture_id}'")))
}

/// Applies an admin review decision to the entry in a single conditional
/// `UPDATE`: the statement matches the texture id, the expected current
/// status, **and** the expected `submitted_at` (NULL-aware), so a withdrawal
/// + resubmission that lands between the caller's read and this write can
/// never be overwritten by a stale review, and two concurrent reviewers
/// (e.g. one approving, one rejecting the same round) serialize on the row
/// instead of stacking decisions. Returns the updated row, or `None` when
/// zero rows matched (the entry is gone, in another state, or moved on).
/// Also touches the texture row so library listings ordered by `updated_at`
/// reflect the review — the caller must run both writes inside one
/// transaction.
pub async fn update_review<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
    status: MinecraftTextureLibraryEntryStatus,
    expected_status: MinecraftTextureLibraryEntryStatus,
    expected_submitted_at: Option<DateTime<Utc>>,
    reviewed_at: DateTime<Utc>,
    reviewer_user_id: Option<i64>,
    review_note: Option<&str>,
) -> Result<Option<texture_library_entry::Model>> {
    use sea_orm::sea_query::Expr;
    let mut filter = texture_library_entry::Column::TextureId.eq(texture_id);
    filter = filter.and(texture_library_entry::Column::Status.eq(expected_status));
    filter = match expected_submitted_at {
        Some(submitted_at) => {
            filter.and(texture_library_entry::Column::SubmittedAt.eq(submitted_at))
        }
        // Historical backfilled rows may carry a NULL `submitted_at`.
        None => filter.and(texture_library_entry::Column::SubmittedAt.is_null()),
    };
    let outcome = texture_library_entry::Entity::update_many()
        .col_expr(
            texture_library_entry::Column::Status,
            Expr::value(status.as_str()),
        )
        .col_expr(
            texture_library_entry::Column::ReviewedAt,
            Expr::value(Some(reviewed_at)),
        )
        .col_expr(
            texture_library_entry::Column::ReviewerUserId,
            Expr::value(reviewer_user_id),
        )
        .col_expr(
            texture_library_entry::Column::ReviewNote,
            Expr::value(review_note.map(str::to_string)),
        )
        .col_expr(
            texture_library_entry::Column::UpdatedAt,
            Expr::value(Some(reviewed_at)),
        )
        .filter(filter)
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if outcome.rows_affected == 0 {
        return Ok(None);
    }
    let updated = find_by_texture(db, texture_id).await?;
    crate::db::repository::minecraft_texture_repo::touch_by_id(db, texture_id).await?;
    Ok(updated)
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

/// Removes every library entry whose texture row carries `hash`. Used by
/// hash-level admin cleanup so the restrictive FK on `texture_id` cannot
/// fail the asset row deletion.
pub async fn delete_all_for_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<()> {
    texture_library_entry::Entity::delete_many()
        .filter(
            texture_library_entry::Column::TextureId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(minecraft_texture::Column::Id)
                    .from(minecraft_texture::Entity)
                    .and_where(minecraft_texture::Column::Hash.eq(hash))
                    .to_owned(),
            ),
        )
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}
