//! Public texture library review rounds: one row per review round. A texture
//! has at most one **active** round (`pending_review` or `published`) at a
//! time — enforced by the submit path under the texture row lock — and
//! superseded rounds stay as history with a terminal status (`rejected` or
//! `withdrawn`). A texture with no round, or only terminal rounds, is not
//! part of the public library.

use std::collections::HashMap;

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::lock::{Locked, LockedOne, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::{minecraft_texture, texture_library_round};
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureEvidence, MinecraftTextureLibraryRoundOrigin,
    MinecraftTextureLibraryRoundStatus,
};
use chrono::{DateTime, Utc};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, ExprTrait, QueryFilter, QueryOrder};

/// The statuses that make a round "active": the texture is in flight or
/// publicly listed, and no new round may be opened for it.
pub const ACTIVE_STATUSES: &[MinecraftTextureLibraryRoundStatus] = &[
    MinecraftTextureLibraryRoundStatus::PendingReview,
    MinecraftTextureLibraryRoundStatus::Published,
];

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

/// Batch-loads the currently **published** round per texture id, keyed by
/// texture id. A texture has at most one active round, so at most one
/// published round. Public catalog views project from exactly these rows, so
/// a texture whose publication was withdrawn after it was selected is simply
/// absent instead of rendering another round's state.
pub async fn list_published_for_texture_ids<C: ConnectionTrait>(
    db: &C,
    texture_ids: &[i64],
) -> Result<HashMap<i64, texture_library_round::Model>> {
    if texture_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = texture_library_round::Entity::find()
        .filter(texture_library_round::Column::TextureId.is_in(texture_ids.iter().copied()))
        .filter(
            texture_library_round::Column::Status.eq(MinecraftTextureLibraryRoundStatus::Published),
        )
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(rows.into_iter().map(|row| (row.texture_id, row)).collect())
}

/// Whether any texture backed by an active blob generation of `hash` carries
/// a `Published` library round: the library-side grant of the Yggdrasil byte
/// route's serving judgment (see
/// [`crate::services::texture::serving_texture_blob_by_hash`]). One indexed
/// statement so a per-request judgment stays cheap.
pub async fn hash_has_published_round<C: ConnectionTrait>(db: &C, hash: &str) -> Result<bool> {
    texture_library_round::Entity::find()
        .filter(
            texture_library_round::Column::Status.eq(MinecraftTextureLibraryRoundStatus::Published),
        )
        .filter(
            texture_library_round::Column::TextureId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(minecraft_texture::Column::Id)
                    .from(minecraft_texture::Entity)
                    .and_where(minecraft_texture::Column::BlobId.in_subquery(
                        crate::db::repository::minecraft_texture_repo::active_blob_ids_for_hash(
                            hash,
                        ),
                    ))
                    .to_owned(),
            ),
        )
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|round| round.is_some())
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
pub async fn find_by_id_locked<C: InTransaction>(
    db: &C,
    round_id: i64,
) -> Result<Option<Locked<'_, texture_library_round::Model>>> {
    texture_library_round::Entity::find_by_id(round_id)
        .one_for_update(db)
        .await
        .map(LockedOne::into_option)
        .map_aster_err(AsterError::database_operation)
}

/// Loads the texture's **active** round (`pending_review` or `published`),
/// if any. At most one exists per texture (submit path invariant).
pub async fn find_active_by_texture<C: InTransaction>(
    db: &C,
    texture_id: i64,
) -> Result<Option<Locked<'_, texture_library_round::Model>>> {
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
        .one_for_update(db)
        .await
        .map(LockedOne::into_option)
        .map_err(AsterError::from)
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
    let latest_round_no = texture_library_round::Entity::find()
        .filter(texture_library_round::Column::TextureId.eq(texture_id))
        .order_by_desc(texture_library_round::Column::RoundNo)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .map(|latest| latest.round_no);
    let next_round_no: i64 = match latest_round_no {
        Some(round_no) => round_no
            .checked_add(1)
            .ok_or_else(|| AsterError::internal_error("texture library round number overflow"))?,
        None => 1,
    };
    let evidence = crate::db::repository::minecraft_texture_repo::evidence_snapshot(db, texture_id)
        .await?
        .ok_or_else(|| AsterError::record_not_found(format!("texture #{texture_id}")))?;
    texture_library_round::Entity::insert(texture_library_round::ActiveModel {
        texture_id: sea_orm::Set(texture_id),
        texture_hash: sea_orm::Set(evidence.hash),
        texture_owner_user_id: sea_orm::Set(evidence.owner_user_id),
        texture_type: sea_orm::Set(evidence.texture_type),
        texture_model: sea_orm::Set(evidence.texture_model),
        texture_display_name: sea_orm::Set(evidence.display_name),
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

/// Latest round evidence snapshot recorded for `texture_id`, if one exists.
pub async fn latest_evidence_for_texture<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<MinecraftTextureEvidence>> {
    let round = find_latest_by_texture(db, texture_id).await?;
    Ok(round.map(|round| MinecraftTextureEvidence {
        hash: round.texture_hash,
        owner_user_id: round.texture_owner_user_id,
        texture_type: round.texture_type,
        texture_model: round.texture_model,
        display_name: round.texture_display_name,
    }))
}

/// Applies a review decision to one round in a single conditional `UPDATE`:
/// the statement matches the round id, the expected current status, **and**
/// the expected `submitted_at` (NULL-aware), so a decision can only land on
/// the exact round the caller read. Returns the updated round, or `None`
/// when zero rows matched (the round moved on, was withdrawn, or is gone).
/// Also touches the texture row so library listings ordered by `updated_at`
/// reflect the decision — the caller must run both writes inside one
/// transaction.
#[expect(
    clippy::too_many_arguments,
    reason = "conditional review update carries the expected round identity and decision"
)]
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
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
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
        crate::db::repository::minecraft_texture_repo::touch_by_id(
            db,
            round.texture_id,
            reviewed_at,
        )
        .await?;
    }
    Ok(updated)
}

/// Whether the texture's latest round is `Withdrawn` — the state a takedown
/// or self-withdrawal leaves behind. New profile bindings of such a texture
/// are refused (the content lost its public grant by a moderation verdict or
/// an explicit departure), while existing bindings keep wearing; resubmission
/// opens a fresh round and lifts the refusal. One indexed read.
pub async fn latest_round_is_withdrawn<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<bool> {
    Ok(find_latest_by_texture(db, texture_id)
        .await?
        .is_some_and(|latest| latest.status == MinecraftTextureLibraryRoundStatus::Withdrawn))
}
