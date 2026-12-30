//! Texture asset lifecycle writes: insert, touch and administrative delete.

use super::TextureAsset;
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_yggdrasil_model::entities::minecraft_texture;
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureBlobState, MinecraftTextureModel, MinecraftTextureType,
};
#[cfg(test)]
use chrono::DateTime;
use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, ModelTrait, Set,
};

/// Input for registering an uploaded texture file as a texture record.
#[derive(Debug, Clone)]
pub struct CreateMinecraftTexture {
    /// Owning user.
    pub user_id: i64,
    /// Texture slot type (skin, cape, ...).
    pub texture_type: MinecraftTextureType,
    /// First-class physical blob backing this asset.
    pub blob_id: i64,
    /// Image width in pixels.
    pub width: i32,
    /// Image height in pixels.
    pub height: i32,
    /// Player model the texture targets (default or slim arms).
    pub texture_model: MinecraftTextureModel,
}

/// Inserts a new texture record with `Private` library status.
///
/// Acquires the blob reference and inserts the asset as two statements, so it
/// takes a transaction: a failed insert must roll the reference back.
pub async fn create(
    db: &DatabaseTransaction,
    input: CreateMinecraftTexture,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<TextureAsset> {
    if !crate::db::repository::texture_blob_repo::increment_ref_count(db, input.blob_id, now)
        .await?
    {
        return Err(blob_reference_refused(db, input.blob_id).await?);
    }
    insert_texture_for_blob(db, input, now).await
}

/// Explains why `increment_ref_count` refused a blob reference.
///
/// The blob id always comes from an earlier read; if the generation was
/// claimed for cleanup (or already deleted) since then, the caller lost a
/// race with retirement rather than referencing a missing row. That outcome
/// is classified as a serialization failure so publication retry loops start
/// over with a fresh lookup (which then publishes a new generation) instead
/// of failing the request.
async fn blob_reference_refused<C: ConnectionTrait>(db: &C, blob_id: i64) -> Result<AsterError> {
    let blob = crate::db::repository::texture_blob_repo::find_by_id(db, blob_id).await?;
    Ok(match blob {
        None => AsterError::database_operation_classified(
            format!("texture blob #{blob_id} was deleted concurrently"),
            aster_forge_db::DatabaseErrorKind::SerializationFailure,
        ),
        Some(blob) if blob.state == MinecraftTextureBlobState::CleanupClaimed => {
            AsterError::database_operation_classified(
                format!("texture blob #{blob_id} was claimed for cleanup concurrently"),
                aster_forge_db::DatabaseErrorKind::SerializationFailure,
            )
        }
        Some(blob) if blob.ref_count == i32::MAX => {
            AsterError::internal_error(format!("texture blob #{blob_id} reference overflow"))
        }
        Some(_) => AsterError::record_not_found(format!("active texture blob #{blob_id}")),
    })
}

async fn insert_texture_for_blob<C: ConnectionTrait>(
    db: &C,
    input: CreateMinecraftTexture,
    now: chrono::DateTime<Utc>,
) -> Result<TextureAsset> {
    let blob = crate::db::repository::texture_blob_repo::find_by_id(db, input.blob_id)
        .await?
        .ok_or_else(|| AsterError::record_not_found(format!("texture blob #{}", input.blob_id)))?;
    let texture = minecraft_texture::ActiveModel {
        user_id: Set(input.user_id),
        texture_type: Set(input.texture_type),
        blob_id: Set(blob.id),
        width: Set(input.width),
        height: Set(input.height),
        texture_model: Set(input.texture_model),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)?;
    Ok(TextureAsset::from_parts(texture, blob))
}

/// Stamps `updated_at` on a texture row (used by review flows so library
/// listings ordered by `updated_at` reflect the change).
pub async fn touch_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let mut active: minecraft_texture::ActiveModel = minecraft_texture::Entity::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .ok_or_else(|| AsterError::record_not_found(format!("texture #{id}")))?
        .into();
    active.updated_at = Set(now);
    active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}

#[cfg(test)]
/// Sets both timestamps for deterministic repository-backed test fixtures.
pub async fn set_created_and_updated_at<C: ConnectionTrait>(
    db: &C,
    id: i64,
    timestamp: DateTime<Utc>,
) -> Result<()> {
    let mut active: minecraft_texture::ActiveModel = minecraft_texture::Entity::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .ok_or_else(|| AsterError::record_not_found(format!("texture #{id}")))?
        .into();
    active.created_at = Set(timestamp);
    active.updated_at = Set(timestamp);
    active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}

/// Deletes any texture asset row by id for administrative cleanup, returning
/// the removed record.
///
/// Returns `None` when the id is unknown. Does not check ownership: callers
/// must first remove every row referencing the asset that cannot outlive it
/// (wardrobe entry and profile bindings). Review rounds and reports are
/// moderation evidence with their own content snapshot and deliberately stay.
/// Deletion gateway: call this only from `services::texture::deletion` (the CI
/// guardrail enforces it), which owns the referencing-row cleanup and cache
/// invalidation side effects. Deleting the row and releasing its blob
/// reference are two statements, so it takes a transaction.
pub(crate) async fn delete_by_id_admin(
    db: &impl aster_forge_db::transaction::InTransaction,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Option<TextureAsset>> {
    let Some(texture) = super::asset::find_by_id(db, id).await? else {
        return Ok(None);
    };
    texture
        .texture
        .clone()
        .delete(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if !crate::db::repository::texture_blob_repo::decrement_ref_count(db, texture.blob_id, now)
        .await?
    {
        return Err(AsterError::internal_error(
            "texture blob reference underflow",
        ));
    }
    Ok(Some(texture))
}
