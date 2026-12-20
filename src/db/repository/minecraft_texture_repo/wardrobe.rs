//! Wardrobe-linked texture lookups and owner-scoped metadata updates.

use super::TextureAsset;
use super::asset::attach_blob;
use super::conditions::{blob_hash_condition, wardrobe_membership_condition};
use super::lock_by_id;
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::minecraft_texture::{self, Entity as MinecraftTexture};
use aster_yggdrasil_model::entities::wardrobe_item;
use aster_yggdrasil_model::types::yggdrasil::{MinecraftTextureModel, MinecraftTextureType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set,
};

/// Partial wardrobe metadata update; `None` fields are left unchanged.
///
/// Double-`Option` fields distinguish clearing a value (`Some(None)`) from leaving it alone
/// (`None`).
#[derive(Debug, Clone)]
pub struct UpdateWardrobeTextureMetadata {
    /// Replaces or clears the wardrobe display name when set.
    pub display_name: Option<Option<String>>,
    /// Replaces the player model when set.
    pub texture_model: Option<MinecraftTextureModel>,
}

/// Finds the user's wardrobe texture matching an upload fingerprint: owner, slot type, content
/// hash, and player model must all match.
///
/// Used to deduplicate re-uploads of the same file; returns `None` on first upload or any
/// mismatch.
pub async fn find_wardrobe_by_fingerprint<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    texture_type: MinecraftTextureType,
    hash: &str,
    texture_model: MinecraftTextureModel,
) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .filter(minecraft_texture::Column::TextureType.eq(texture_type))
        .filter(blob_hash_condition(hash))
        .filter(minecraft_texture::Column::TextureModel.eq(texture_model))
        .filter(wardrobe_membership_condition())
        .order_by_asc(minecraft_texture::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Finds a user's wardrobe texture by exact display name.
///
/// Display names are unique per user; returns `None` when the user has no wardrobe texture
/// under that name.
pub async fn find_wardrobe_by_display_name<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    display_name: &str,
) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .filter(wardrobe_membership_condition())
        .filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .and_where(wardrobe_item::Column::UserId.eq(user_id))
                    .and_where(wardrobe_item::Column::DisplayName.eq(display_name))
                    .to_owned(),
            ),
        )
        .order_by_asc(minecraft_texture::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Updates wardrobe metadata on a texture owned by `user_id`.
///
/// Returns `None` without modifying anything when the texture belongs to another user or is
/// not a wardrobe item.
///
/// Takes the owner's profile row lock first, like every other owner-level wardrobe write
/// (collection, library copy): the model change below rewrites the entry's fingerprint, the
/// `(user_id, fingerprint)` tuple a concurrent collection of another asset of the same owner
/// inserts. Without this lock the two transactions meet at the unique index instead of
/// serializing on the owner row. The lock also reports a purged owner: its assets are gone
/// with it, so the update reports the asset as absent.
pub async fn update_wardrobe_metadata_for_user<C: InTransaction>(
    db: &C,
    texture: TextureAsset,
    user_id: i64,
    input: UpdateWardrobeTextureMetadata,
    clock: &aster_forge_db::clock::TxnClock,
) -> Result<Option<TextureAsset>> {
    if texture.user_id != user_id {
        return Ok(None);
    }
    // The owner lock precedes the asset row lock, the order every owner-level
    // wardrobe write uses (uploads, bound-asset collection, library copies),
    // so this update cannot interleave with one of them at the wardrobe's
    // `(user_id, fingerprint)` index while its rewrite below is in flight.
    if crate::db::repository::account_profile_repo::lock_by_id(db, user_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let Some(texture) = lock_by_id(db, texture.id).await? else {
        return Ok(None);
    };
    let now = clock.now(&texture)?;
    let mut active: minecraft_texture::ActiveModel = texture.into_row().texture.into();
    if let Some(texture_model) = input.texture_model {
        active.texture_model = Set(texture_model);
    }
    active.updated_at = Set(now);
    let row = active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let updated = attach_blob(db, row).await?;
    if input.texture_model.is_some() {
        // The model is part of the wardrobe fingerprint; a collision with
        // another entry of the owner fails with a classified
        // `UniqueConstraint` error.
        crate::db::repository::wardrobe_item_repo::refresh_fingerprint(db, &updated).await?;
    }
    Ok(Some(updated))
}
