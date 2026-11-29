//! Wardrobe collection entries: the explicit "this asset is in my wardrobe"
//! rows. Ownership is inherited from the texture asset; a texture belongs to
//! at most one wardrobe.

use aster_yggdrasil_model::entities::{minecraft_texture, wardrobe_item};
use std::collections::HashMap;

use crate::errors::{AsterError, MapAsterErr, Result};
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};

/// Inserts a wardrobe entry for `texture_id`; returns the created row.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    texture_id: i64,
    display_name: Option<&str>,
) -> Result<wardrobe_item::Model> {
    let now = chrono::Utc::now();
    wardrobe_item::ActiveModel {
        user_id: sea_orm::Set(user_id),
        texture_id: sea_orm::Set(texture_id),
        display_name: sea_orm::Set(display_name.map(str::to_string)),
        created_at: sea_orm::Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Reports whether `texture_id` currently sits in its owner's wardrobe.
pub async fn exists_for_texture<C: ConnectionTrait>(db: &C, texture_id: i64) -> Result<bool> {
    wardrobe_item::Entity::find()
        .filter(wardrobe_item::Column::TextureId.eq(texture_id))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|entry| entry.is_some())
}

/// Loads a wardrobe entry by texture id.
pub async fn find_by_texture<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<wardrobe_item::Model>> {
    wardrobe_item::Entity::find()
        .filter(wardrobe_item::Column::TextureId.eq(texture_id))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Replaces or clears the wardrobe display name.
/// Updates a wardrobe entry's display label (`None` clears it). Returns
/// `false` when no entry exists for the texture — callers that require
/// membership should treat that as `NotFound` inside their transaction
/// instead of committing a partial update.
pub async fn update_display_name<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
    display_name: Option<&str>,
) -> Result<bool> {
    let Some(entry) = find_by_texture(db, texture_id).await? else {
        return Ok(false);
    };
    let mut entry: wardrobe_item::ActiveModel = entry.into();
    entry.display_name = sea_orm::Set(display_name.map(str::to_string));
    entry
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(true)
}

/// Removes a wardrobe entry (the texture asset itself is unaffected).
pub async fn delete_for_texture<C: ConnectionTrait>(db: &C, texture_id: i64) -> Result<()> {
    wardrobe_item::Entity::delete_many()
        .filter(wardrobe_item::Column::TextureId.eq(texture_id))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}

/// Batch-loads wardrobe entries by texture id, keyed by texture id.
pub async fn list_for_texture_ids<C: ConnectionTrait>(
    db: &C,
    texture_ids: &[i64],
) -> Result<HashMap<i64, wardrobe_item::Model>> {
    if texture_ids.is_empty() {
        return Ok(HashMap::new());
    }
    wardrobe_item::Entity::find()
        .filter(wardrobe_item::Column::TextureId.is_in(texture_ids.iter().copied()))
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

/// Removes every wardrobe entry whose texture row carries `hash`. Used by
/// hash-level admin cleanup so the restrictive FK on `texture_id` cannot
/// fail the asset row deletion.
pub async fn delete_all_for_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<()> {
    wardrobe_item::Entity::delete_many()
        .filter(
            wardrobe_item::Column::TextureId.in_subquery(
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

/// Removes every wardrobe entry owned by `user_id`; returns the texture ids
/// whose entries were read and removed. The delete targets exactly the ids
/// read in this call, so a concurrent entry created between the read and the
/// delete is left alone — and correctly not reported as removed.
pub async fn delete_all_for_user<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<Vec<i64>> {
    let entries = wardrobe_item::Entity::find()
        .filter(wardrobe_item::Column::UserId.eq(user_id))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    // Delete by the read row ids, not by `texture_id`: an entry deleted and
    // recreated for the same texture between the read and this delete must
    // survive (the doc promise: entries created after the read are left
    // alone and not reported as removed).
    // Delete row-by-row so the returned texture ids reflect what this call
    // actually removed: an entry deleted (and possibly recreated for the
    // same texture) by a concurrent transaction is not reported.
    let mut texture_ids = Vec::with_capacity(entries.len());
    for entry in entries {
        let outcome = wardrobe_item::Entity::delete_by_id(entry.id)
            .exec(db)
            .await
            .map_aster_err(AsterError::database_operation)?;
        if outcome.rows_affected > 0 {
            texture_ids.push(entry.texture_id);
        }
    }
    Ok(texture_ids)
}
