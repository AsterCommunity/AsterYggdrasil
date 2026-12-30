//! Texture asset rows: blob joins, single-asset reads, counts and row locks.

use super::conditions::{
    active_blob_ids_for_hash, blob_hash_condition, library_published_condition,
    wardrobe_membership_condition,
};
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::lock::{Locked, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::minecraft_texture::{self, Entity as MinecraftTexture};
use aster_yggdrasil_model::entities::texture_blob;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureEvidence;
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Select,
};
use std::ops::Deref;

/// Logical texture metadata together with the first-class physical blob it references.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureAsset {
    /// Logical user/profile/library asset row.
    pub texture: minecraft_texture::Model,
    /// Physical object row and cleanup lifecycle.
    pub blob: texture_blob::Model,
    /// Content identity projection owned by the blob.
    pub hash: String,
    /// Object storage key projection owned by the blob.
    pub storage_key: String,
    /// MIME type projection owned by the blob.
    pub mime_type: String,
    /// File size projection owned by the blob.
    pub file_size: i64,
}

impl TextureAsset {
    pub(crate) fn from_parts(texture: minecraft_texture::Model, blob: texture_blob::Model) -> Self {
        Self {
            hash: blob.hash.clone(),
            storage_key: blob.storage_key.clone(),
            mime_type: blob.mime_type.clone(),
            file_size: blob.file_size,
            texture,
            blob,
        }
    }
}

impl Deref for TextureAsset {
    type Target = minecraft_texture::Model;

    fn deref(&self) -> &Self::Target {
        &self.texture
    }
}

pub(crate) async fn attach_blob<C: ConnectionTrait>(
    db: &C,
    texture: minecraft_texture::Model,
) -> Result<TextureAsset> {
    let blob = crate::db::repository::texture_blob_repo::find_by_id(db, texture.blob_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found(format!("texture blob '{}'", texture.blob_id))
        })?;
    Ok(TextureAsset::from_parts(texture, blob))
}

/// Runs an asset listing query with its blobs joined in the same statement.
///
/// One statement reads a consistent asset/blob pair per row: a concurrent
/// deletion cannot remove a blob between two reads, and no per-row id list
/// is bound (SQLite caps bind parameters). The inner join cannot drop rows
/// because `blob_id` is a non-null foreign key with `NO ACTION` semantics.
pub(super) async fn load_assets<C: ConnectionTrait>(
    db: &C,
    query: Select<MinecraftTexture>,
) -> Result<Vec<TextureAsset>> {
    Ok(query
        .find_both_related(texture_blob::Entity)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .into_iter()
        .map(|(texture, blob)| TextureAsset::from_parts(texture, blob))
        .collect())
}

/// Counts all texture records.
pub async fn count_all<C: ConnectionTrait>(db: &C) -> Result<u64> {
    MinecraftTexture::find()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Counts textures owned by `user_id`.
pub async fn count_by_user_id<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<u64> {
    MinecraftTexture::find()
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Counts textures uploaded in the `[start, end)` interval.
pub async fn count_created_between<C: ConnectionTrait>(
    db: &C,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<u64> {
    MinecraftTexture::find()
        .filter(minecraft_texture::Column::CreatedAt.gte(start))
        .filter(minecraft_texture::Column::CreatedAt.lt(end))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a texture by id scoped to its owner.
///
/// Returns `None` when the texture does not exist or belongs to a different user.
pub async fn find_by_id_for_user<C: ConnectionTrait>(
    db: &C,
    id: i64,
    user_id: i64,
) -> Result<Option<TextureAsset>> {
    let texture = MinecraftTexture::find()
        .filter(minecraft_texture::Column::Id.eq(id))
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match texture {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Loads a texture by id, regardless of owner.
///
/// Returns `None` when no texture with that id exists.
pub async fn find_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<Option<TextureAsset>> {
    let texture = MinecraftTexture::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match texture {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Batch-loads textures by id, ordered by id ascending.
///
/// An empty `ids` slice returns an empty list without querying; unknown ids are simply absent.
pub async fn find_by_ids<C: ConnectionTrait>(db: &C, ids: &[i64]) -> Result<Vec<TextureAsset>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    load_assets(
        db,
        MinecraftTexture::find()
            .filter(minecraft_texture::Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(minecraft_texture::Column::Id),
    )
    .await
}

/// Loads a texture readable through the public wardrobe: wardrobe membership
/// and a published library round must both hold — the published round is what
/// makes an asset public.
///
/// Returns `None` when either condition fails.
pub async fn find_public_wardrobe_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(minecraft_texture::Column::Id.eq(id))
        .filter(wardrobe_membership_condition())
        .filter(library_published_condition())
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Lists the ids of every asset the account owns, regardless of wardrobe
/// membership or bindings, in id order. Account deletion routes each one
/// through the deletion gateway.
pub async fn list_ids_by_owner<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<Vec<i64>> {
    MinecraftTexture::find()
        .select_only()
        .column(minecraft_texture::Column::Id)
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .order_by_asc(minecraft_texture::Column::Id)
        .into_tuple::<i64>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Lists every texture record across all owners, ordered by id ascending.
pub async fn list_all<C: ConnectionTrait>(db: &C) -> Result<Vec<TextureAsset>> {
    load_assets(
        db,
        MinecraftTexture::find().order_by_asc(minecraft_texture::Column::Id),
    )
    .await
}

/// Loads logical assets referencing active physical generations of this hash.
pub async fn list_by_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<Vec<TextureAsset>> {
    load_assets(
        db,
        MinecraftTexture::find()
            .filter(blob_hash_condition(hash))
            .order_by_asc(minecraft_texture::Column::Id),
    )
    .await
}

/// Loads an arbitrary texture record with the given content hash.
///
/// Returns `None` when the hash is unknown; used mainly to check whether a file was already
/// uploaded by anyone.
pub async fn find_by_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(blob_hash_condition(hash))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Reports whether `hash` still resolves to the blob generation stored under
/// `storage_key`, i.e. whether [`find_by_hash`] would return an asset with
/// that key. One indexed statement; validates a cached hash lookup on hit.
pub async fn hash_resolves_to_storage_key<C: ConnectionTrait>(
    db: &C,
    hash: &str,
    storage_key: &str,
) -> Result<bool> {
    let mut generation = active_blob_ids_for_hash(hash);
    generation.and_where(texture_blob::Column::StorageKey.eq(storage_key));
    MinecraftTexture::find()
        .select_only()
        .column(minecraft_texture::Column::Id)
        .filter(minecraft_texture::Column::BlobId.in_subquery(generation))
        .into_tuple::<i64>()
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|texture_id| texture_id.is_some())
}

/// Captures the moderation evidence snapshot for `texture_id`, or `None` when
/// the asset is gone. Moderation rows store this snapshot so review rounds and
/// reports keep the hash, owner and display metadata after hard deletion.
pub async fn evidence_snapshot<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<MinecraftTextureEvidence>> {
    let Some(texture) = find_by_id(db, texture_id).await? else {
        return Ok(None);
    };
    let display_name = crate::db::repository::wardrobe_item_repo::find_by_texture(db, texture.id)
        .await?
        .and_then(|item| item.display_name);
    Ok(Some(MinecraftTextureEvidence {
        hash: texture.hash.clone(),
        owner_user_id: texture.user_id,
        texture_type: texture.texture_type,
        texture_model: texture.texture_model,
        display_name,
    }))
}

/// Locks the texture row for the rest of the caller's transaction
/// (`SELECT ... FOR UPDATE` on PostgreSQL/MySQL; a plain read on SQLite,
/// where the single-writer model provides the same serialization). Blocks
/// concurrent rows referencing this asset via foreign-key checks (e.g. a
/// wardrobe entry insert) until the transaction commits. Returns `None`
/// when the id is unknown.
pub async fn lock_by_id<C: InTransaction>(
    db: &C,
    id: i64,
) -> Result<Option<Locked<'_, TextureAsset>>> {
    let Some(texture) = MinecraftTexture::find()
        .filter(minecraft_texture::Column::Id.eq(id))
        .one_for_update(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .into_option()
    else {
        return Ok(None);
    };
    let asset = attach_blob(db, (*texture).clone()).await?;
    Ok(Some(texture.map(|_| asset)))
}
