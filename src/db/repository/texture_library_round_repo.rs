//! Public texture library review rounds: one row per review round. A texture
//! has at most one **active** round (`pending_review` or `published`) at a
//! time — enforced by the submit path under the texture row lock — and
//! superseded rounds stay as history with a terminal status (`rejected` or
//! `withdrawn`). A texture with no round, or only terminal rounds, is not
//! part of the public library.

use std::collections::HashMap;

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::{minecraft_texture, texture_library_round};
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureLibraryRoundOrigin, MinecraftTextureLibraryRoundStatus,
};
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, ExprTrait, QueryFilter, QueryOrder, QuerySelect,
    Statement,
};

/// The statuses that make a round "active": the texture is in flight or
/// publicly listed, and no new round may be opened for it.
pub const ACTIVE_STATUSES: &[MinecraftTextureLibraryRoundStatus] = &[
    MinecraftTextureLibraryRoundStatus::PendingReview,
    MinecraftTextureLibraryRoundStatus::Published,
];

/// The `texture_id IN (SELECT ...)` subquery for library-published textures.
pub fn published_subquery(db: &impl ConnectionTrait) -> Statement {
    Statement::from_string(
        db.get_database_backend(),
        "SELECT texture_id FROM texture_library_rounds WHERE status = 'published'",
    )
}

/// The `texture_id IN (SELECT ...)` subquery for rounds with a status.
pub fn status_subquery(
    db: &impl ConnectionTrait,
    status: MinecraftTextureLibraryRoundStatus,
) -> Statement {
    Statement::from_string(
        db.get_database_backend(),
        format!(
            "SELECT texture_id FROM texture_library_rounds WHERE status = '{}'",
            status.as_str()
        ),
    )
}

/// The `texture_id IN (SELECT ...)` subquery for textures with an active
/// round (`pending_review` or `published`).
pub fn active_subquery(db: &impl ConnectionTrait) -> Statement {
    Statement::from_string(
        db.get_database_backend(),
        "SELECT texture_id FROM texture_library_rounds WHERE status IN ('pending_review', 'published')",
    )
}

/// Batch-loads the **latest** round per texture id, keyed by texture id.
/// "Latest" is the highest `id` (rounds are appended, never updated in
/// place), which is what admin views render.
pub async fn list_latest_for_texture_ids<C: ConnectionTrait>(
    db: &C,
    texture_ids: &[i64],
) -> Result<HashMap<i64, texture_library_round::Model>> {
    if texture_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = texture_library_round::Entity::find()
        .filter(texture_library_round::Column::TextureId.is_in(texture_ids.iter().copied()))
        .order_by_desc(texture_library_round::Column::Id)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let mut latest: HashMap<i64, texture_library_round::Model> = HashMap::new();
    for row in rows {
        latest.entry(row.texture_id).or_insert(row);
    }
    Ok(latest)
}

/// Loads a round by id (the review decisions' handle).
pub async fn find_by_id<C: ConnectionTrait>(
    db: &C,
    round_id: i64,
) -> Result<Option<texture_library_round::Model>> {
    texture_library_round::Entity::find_by_id(round_id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a round by id with a row lock (`SELECT ... FOR UPDATE` on
/// PostgreSQL/MySQL; a plain read on SQLite, where the single-writer model
/// provides the same serialization). Review decisions must resolve the
/// round through this so the conditional UPDATE's expectations can never be
/// met by a round that moved on before the lock was acquired.
pub async fn find_by_id_locked<C: ConnectionTrait>(
    db: &C,
    round_id: i64,
) -> Result<Option<texture_library_round::Model>> {
    let query = texture_library_round::Entity::find_by_id(round_id);
    let round = match db.get_database_backend() {
        sea_orm::DatabaseBackend::Postgres | sea_orm::DatabaseBackend::MySql => {
            query.lock_exclusive().one(db).await
        }
        _ => query.one(db).await,
    }
    .map_aster_err(AsterError::database_operation)?;
    Ok(round)
}

/// Loads the texture's **active** round (`pending_review` or `published`),
/// if any. At most one exists per texture (submit path invariant).
pub async fn find_active_by_texture<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<texture_library_round::Model>> {
    texture_library_round::Entity::find()
        .filter(texture_library_round::Column::TextureId.eq(texture_id))
        .filter(
            texture_library_round::Column::Status.is_in(
                ACTIVE_STATUSES
                    .iter()
                    .copied()
                    .map(|status| status.as_str()),
            ),
        )
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Creates a new review round for the texture with the next per-texture
/// `round_no`. The caller must hold the texture row lock and have verified
/// that no active round exists.
pub async fn create_round<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
    origin: MinecraftTextureLibraryRoundOrigin,
    status: MinecraftTextureLibraryRoundStatus,
    submitted_at: DateTime<Utc>,
    reviewed_at: Option<DateTime<Utc>>,
) -> Result<texture_library_round::Model> {
    let next_round_no: i64 = texture_library_round::Entity::find()
        .filter(texture_library_round::Column::TextureId.eq(texture_id))
        .order_by_desc(texture_library_round::Column::RoundNo)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .map_or(1, |latest| latest.round_no + 1);
    texture_library_round::Entity::insert(texture_library_round::ActiveModel {
        texture_id: sea_orm::Set(texture_id),
        origin: sea_orm::Set(origin),
        status: sea_orm::Set(status),
        round_no: sea_orm::Set(next_round_no),
        submitted_at: sea_orm::Set(Some(submitted_at)),
        reviewed_at: sea_orm::Set(reviewed_at),
        reviewer_user_id: sea_orm::Set(None),
        review_note: sea_orm::Set(None),
        created_at: sea_orm::Set(submitted_at),
        updated_at: sea_orm::Set(submitted_at),
        ..Default::default()
    })
    .exec(db)
    .await
    .map_aster_err(AsterError::database_operation)?;
    find_latest_by_texture(db, texture_id)
        .await?
        .ok_or_else(|| AsterError::internal_error(format!("library round #{texture_id}")))
}

/// Re-stamps an in-flight pending round's submission time (same round,
/// fresh submission on a duplicate submit click). The `UPDATE` is
/// conditional on `status = pending_review`. Returns `false` when the round
/// moved on.
pub async fn refresh_pending_submitted_at<C: ConnectionTrait>(
    db: &C,
    round_id: i64,
    submitted_at: DateTime<Utc>,
) -> Result<bool> {
    use sea_orm::sea_query::Expr;
    let outcome = texture_library_round::Entity::update_many()
        .col_expr(
            texture_library_round::Column::SubmittedAt,
            Expr::value(Some(submitted_at)),
        )
        .col_expr(
            texture_library_round::Column::UpdatedAt,
            Expr::value(Some(submitted_at)),
        )
        .filter(texture_library_round::Column::Id.eq(round_id))
        .filter(
            texture_library_round::Column::Status
                .eq(MinecraftTextureLibraryRoundStatus::PendingReview),
        )
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(outcome.rows_affected > 0)
}

/// Loads the texture's latest round (highest `id`).
pub async fn find_latest_by_texture<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<texture_library_round::Model>> {
    texture_library_round::Entity::find()
        .filter(texture_library_round::Column::TextureId.eq(texture_id))
        .order_by_desc(texture_library_round::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Applies a review decision to one round in a single conditional `UPDATE`:
/// the statement matches the round id, the expected current status, **and**
/// the expected `submitted_at` (NULL-aware), so a decision can only land on
/// the exact round the caller read. Returns the updated round, or `None`
/// when zero rows matched (the round moved on, was withdrawn, or is gone).
/// Also touches the texture row so library listings ordered by `updated_at`
/// reflect the decision — the caller must run both writes inside one
/// transaction.
pub async fn update_review<C: ConnectionTrait>(
    db: &C,
    round_id: i64,
    status: MinecraftTextureLibraryRoundStatus,
    expected_status: MinecraftTextureLibraryRoundStatus,
    expected_submitted_at: Option<DateTime<Utc>>,
    reviewed_at: DateTime<Utc>,
    reviewer_user_id: Option<i64>,
    review_note: Option<&str>,
) -> Result<Option<texture_library_round::Model>> {
    use sea_orm::sea_query::Expr;
    let mut filter = texture_library_round::Column::Id.eq(round_id);
    filter = filter.and(texture_library_round::Column::Status.eq(expected_status));
    filter = match expected_submitted_at {
        Some(submitted_at) => {
            filter.and(texture_library_round::Column::SubmittedAt.eq(submitted_at))
        }
        // Historical backfilled rounds may carry a NULL `submitted_at`.
        None => filter.and(texture_library_round::Column::SubmittedAt.is_null()),
    };
    let outcome = texture_library_round::Entity::update_many()
        .col_expr(
            texture_library_round::Column::Status,
            Expr::value(status.as_str()),
        )
        .col_expr(
            texture_library_round::Column::ReviewedAt,
            Expr::value(Some(reviewed_at)),
        )
        .col_expr(
            texture_library_round::Column::ReviewerUserId,
            Expr::value(reviewer_user_id),
        )
        .col_expr(
            texture_library_round::Column::ReviewNote,
            Expr::value(review_note.map(str::to_string)),
        )
        .col_expr(
            texture_library_round::Column::UpdatedAt,
            Expr::value(Some(reviewed_at)),
        )
        .filter(filter)
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if outcome.rows_affected == 0 {
        return Ok(None);
    }
    let updated = find_by_id(db, round_id).await?;
    if let Some(round) = updated.as_ref() {
        crate::db::repository::minecraft_texture_repo::touch_by_id(db, round.texture_id).await?;
    }
    Ok(updated)
}

/// Removes every round for a texture entirely: the texture returns to the
/// never-submitted state (used when a wardrobe texture is hard-deleted).
pub async fn delete_for_texture<C: ConnectionTrait>(db: &C, texture_id: i64) -> Result<()> {
    texture_library_round::Entity::delete_many()
        .filter(texture_library_round::Column::TextureId.eq(texture_id))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}

/// Removes every library round whose texture row carries `hash`. Used by
/// hash-level admin cleanup so the restrictive FK on `texture_id` cannot
/// fail the asset row deletion.
pub async fn delete_all_for_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<()> {
    texture_library_round::Entity::delete_many()
        .filter(
            texture_library_round::Column::TextureId.in_subquery(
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
