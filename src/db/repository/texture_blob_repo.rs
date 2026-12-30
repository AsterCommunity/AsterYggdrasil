//! Repository for first-class texture object generations.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::minecraft_texture_report;
use aster_yggdrasil_model::entities::texture_blob::{self, Entity as TextureBlob};
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureBlobState, MinecraftTextureReportStatus,
};
use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, ExprTrait, QueryFilter,
    QueryOrder, Set,
};

/// Input required to create or adopt a content-addressed texture blob.
#[derive(Debug, Clone, Copy)]
pub struct CreateTextureBlob<'a> {
    /// Content hash.
    pub hash: &'a str,
    /// Object storage key.
    pub storage_key: &'a str,
    /// Object MIME type.
    pub mime_type: &'a str,
    /// Object size.
    pub file_size: i64,
}

/// Loads an active blob by content hash.
pub async fn find_active_by_hash<C: ConnectionTrait>(
    db: &C,
    hash: &str,
) -> Result<Option<texture_blob::Model>> {
    TextureBlob::find()
        .filter(texture_blob::Column::Hash.eq(hash))
        .filter(texture_blob::Column::State.eq(MinecraftTextureBlobState::Active))
        .filter(texture_blob::Column::ActiveHash.eq(hash))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a blob by id.
pub async fn find_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
) -> Result<Option<texture_blob::Model>> {
    TextureBlob::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Creates an unreferenced active blob; asset insertion acquires its reference.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    input: CreateTextureBlob<'_>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<texture_blob::Model> {
    texture_blob::ActiveModel {
        hash: Set(input.hash.to_owned()),
        active_hash: Set(Some(input.hash.to_owned())),
        storage_key: Set(input.storage_key.to_owned()),
        mime_type: Set(input.mime_type.to_owned()),
        file_size: Set(input.file_size),
        ref_count: Set(0),
        state: Set(MinecraftTextureBlobState::Active),
        cleanup_pending_since: Set(Some(now)),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Persists an upload generation before any object IO. Upload reservations do
/// not occupy the active-hash slot; publication arbitrates concurrent uploads.
pub async fn reserve_upload<C: ConnectionTrait>(
    db: &C,
    input: CreateTextureBlob<'_>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<texture_blob::Model> {
    texture_blob::ActiveModel {
        hash: Set(input.hash.to_owned()),
        active_hash: Set(None),
        storage_key: Set(input.storage_key.to_owned()),
        mime_type: Set(input.mime_type.to_owned()),
        file_size: Set(input.file_size),
        ref_count: Set(0),
        state: Set(MinecraftTextureBlobState::Uploading),
        cleanup_pending_since: Set(Some(now)),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_err(AsterError::from)
}

/// Publishes an uploaded reservation. The caller inserts its first asset in
/// the same transaction; the unique hash slot arbitrates publication races.
pub async fn activate_upload<C: ConnectionTrait>(
    db: &C,
    id: i64,
    hash: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let result = TextureBlob::update_many()
        .col_expr(
            texture_blob::Column::State,
            sea_orm::sea_query::Expr::value(MinecraftTextureBlobState::Active),
        )
        .col_expr(
            texture_blob::Column::ActiveHash,
            sea_orm::sea_query::Expr::value(Some(hash.to_owned())),
        )
        .col_expr(
            texture_blob::Column::CleanupPendingSince,
            sea_orm::sea_query::Expr::value::<Option<chrono::DateTime<Utc>>>(None),
        )
        .col_expr(
            texture_blob::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(texture_blob::Column::Id.eq(id))
        .filter(texture_blob::Column::Hash.eq(hash))
        .filter(texture_blob::Column::State.eq(MinecraftTextureBlobState::Uploading))
        .filter(texture_blob::Column::RefCount.eq(0))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Atomically adopts one existing active blob reference.
pub async fn increment_ref_count<C: ConnectionTrait>(
    db: &C,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    let result = TextureBlob::update_many()
        .col_expr(
            texture_blob::Column::CleanupPendingSince,
            sea_orm::sea_query::Expr::value::<Option<chrono::DateTime<Utc>>>(None),
        )
        .col_expr(
            texture_blob::Column::RefCount,
            sea_orm::sea_query::Expr::col(texture_blob::Column::RefCount).add(1),
        )
        .col_expr(
            texture_blob::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(texture_blob::Column::Id.eq(id))
        .filter(texture_blob::Column::State.eq(MinecraftTextureBlobState::Active))
        .filter(texture_blob::Column::RefCount.gte(0))
        .filter(texture_blob::Column::RefCount.lt(i32::MAX))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}

/// Atomically releases one logical asset reference.
pub async fn decrement_ref_count<C: ConnectionTrait>(
    db: &C,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    let result = TextureBlob::update_many()
        .col_expr(
            texture_blob::Column::CleanupPendingSince,
            sea_orm::sea_query::Expr::case(
                sea_orm::Condition::all().add(texture_blob::Column::RefCount.eq(1)),
                sea_orm::sea_query::Expr::value(Some(now)),
            )
            .finally(sea_orm::sea_query::Expr::col(
                texture_blob::Column::CleanupPendingSince,
            ))
            .into(),
        )
        .col_expr(
            texture_blob::Column::RefCount,
            sea_orm::sea_query::Expr::case(
                sea_orm::Condition::all().add(texture_blob::Column::RefCount.gt(0)),
                sea_orm::sea_query::Expr::col(texture_blob::Column::RefCount).sub(1),
            )
            .finally(0)
            .into(),
        )
        .col_expr(
            texture_blob::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(texture_blob::Column::Id.eq(id))
        .filter(texture_blob::Column::State.eq(MinecraftTextureBlobState::Active))
        .filter(texture_blob::Column::RefCount.gt(0))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}

/// Claims an unreferenced blob generation for physical cleanup and releases
/// the active-hash slot so a new generation can be uploaded concurrently.
/// The claim is refused while any pending moderation report names the blob's
/// hash: the single atomic statement checks both `ref_count = 0` and the
/// absence of pending reports, so a report filed between a caller's check and
/// this write cannot lose its evidence bytes.
pub async fn claim_cleanup<C: ConnectionTrait>(
    db: &C,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let result = TextureBlob::update_many()
        .col_expr(
            texture_blob::Column::ActiveHash,
            sea_orm::sea_query::Expr::value::<Option<String>>(None),
        )
        .col_expr(
            texture_blob::Column::State,
            sea_orm::sea_query::Expr::value(MinecraftTextureBlobState::CleanupClaimed),
        )
        .col_expr(
            texture_blob::Column::CleanupPendingSince,
            sea_orm::sea_query::Expr::col(texture_blob::Column::CleanupPendingSince)
                .if_null(sea_orm::sea_query::Expr::value(now)),
        )
        .col_expr(
            texture_blob::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(texture_blob::Column::Id.eq(id))
        .filter(texture_blob::Column::State.is_in([
            MinecraftTextureBlobState::Active,
            MinecraftTextureBlobState::Uploading,
        ]))
        .filter(texture_blob::Column::RefCount.eq(0))
        .filter(
            texture_blob::Column::Hash.not_in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(minecraft_texture_report::Column::TextureHash)
                    .from(minecraft_texture_report::Entity)
                    .and_where(
                        minecraft_texture_report::Column::Status
                            .eq(MinecraftTextureReportStatus::Pending),
                    )
                    .to_owned(),
            ),
        )
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}

/// Deletes a cleanup-claimed blob generation only when it is still claimed.
pub async fn delete_claimed<C: ConnectionTrait>(db: &C, id: i64) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let result = TextureBlob::delete_many()
        .filter(texture_blob::Column::Id.eq(id))
        .filter(texture_blob::Column::State.eq(MinecraftTextureBlobState::CleanupClaimed))
        .filter(texture_blob::Column::RefCount.eq(0))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}

/// Claims a stale upload reservation without making it adoptable again.
pub async fn claim_stale_upload<C: ConnectionTrait>(
    db: &C,
    id: i64,
    cutoff: chrono::DateTime<Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let result = TextureBlob::update_many()
        .col_expr(
            texture_blob::Column::State,
            sea_orm::sea_query::Expr::value(MinecraftTextureBlobState::CleanupClaimed),
        )
        .col_expr(
            texture_blob::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(texture_blob::Column::Id.eq(id))
        .filter(texture_blob::Column::State.eq(MinecraftTextureBlobState::Uploading))
        .filter(texture_blob::Column::RefCount.eq(0))
        .filter(texture_blob::Column::UpdatedAt.lt(cutoff))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Finds a blob by storage key, including generations currently being retired.
pub async fn find_by_storage_key<C: ConnectionTrait>(
    db: &C,
    storage_key: &str,
) -> Result<Option<texture_blob::Model>> {
    TextureBlob::find()
        .filter(texture_blob::Column::StorageKey.eq(storage_key))
        .order_by_desc(texture_blob::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Lists all generations, including abandoned upload reservations.
pub async fn list_all<C: ConnectionTrait>(db: &C) -> Result<Vec<texture_blob::Model>> {
    TextureBlob::find()
        .order_by_asc(texture_blob::Column::Id)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
}
