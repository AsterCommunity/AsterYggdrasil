//! Wardrobe collection entries: the explicit "this asset is in my wardrobe"
//! rows. Ownership is inherited from the texture asset; a texture belongs to
//! at most one wardrobe.

use aster_yggdrasil_model::entities::wardrobe_item;
use std::collections::HashMap;

use crate::db::repository::minecraft_texture_repo::TextureAsset;
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::clock::TxnClock;
use aster_forge_db::lock::{Locked, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};

/// Identity of a collected texture within one user's wardrobe: slot type,
/// player model, and content hash. Stored on the entry and unique per user
/// (`idx_wardrobe_items_user_fingerprint`); must match the backfill in
/// migration `m20261130_000001`.
pub(crate) fn wardrobe_fingerprint(texture: &TextureAsset) -> String {
    format!(
        "{}:{}:{}",
        texture.texture_type.as_str(),
        texture.texture_model.as_str(),
        texture.hash
    )
}

fn new_entry(
    texture: &TextureAsset,
    display_name: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> wardrobe_item::ActiveModel {
    wardrobe_item::ActiveModel {
        user_id: Set(texture.user_id),
        texture_id: Set(texture.id),
        display_name: Set(display_name.map(str::to_string)),
        fingerprint: Set(Some(wardrobe_fingerprint(texture))),
        created_at: Set(now),
        ..Default::default()
    }
}

/// Inserts the wardrobe entry for a freshly created asset; returns the row.
///
/// The owner is the asset's owner. A duplicate fingerprint fails with a
/// classified `UniqueConstraint` error, which publication retry loops treat
/// as "another writer collected this fingerprint first" and start over.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    texture: &TextureAsset,
    display_name: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<wardrobe_item::Model> {
    new_entry(texture, display_name, now)
        .insert(db)
        .await
        .map_err(AsterError::from)
}

/// Outcome of [`collect_or_find_duplicate`].
#[derive(Debug)]
pub enum CollectOutcome {
    /// The asset is in its owner's wardrobe; `inserted` tells whether this
    /// call created the entry or found one a concurrent writer created.
    Collected {
        /// The asset's wardrobe entry.
        entry: wardrobe_item::Model,
        /// Whether this call created the entry.
        inserted: bool,
    },
    /// Another asset of the same owner already holds this fingerprint.
    Duplicate(wardrobe_item::Model),
}

/// Brings an existing asset into its owner's wardrobe unless the owner
/// already collects the same fingerprint, deciding atomically through the
/// unique constraints instead of a read-then-insert.
///
/// The insert ignores every unique conflict (`ON CONFLICT DO NOTHING` /
/// MySQL `ON DUPLICATE KEY UPDATE id = id`): a conflict on `texture_id`
/// means the asset is already collected, a conflict on `(user_id,
/// fingerprint)` means another asset holds the fingerprint. The follow-up
/// reads report which one won; an existing entry, including its display
/// name, is never overwritten.
///
/// `inserted` comes from a membership read before the insert, not from the
/// affected-row count: MySQL connections report a matched-but-unchanged
/// `ON DUPLICATE KEY UPDATE` row as affected. It is exact under the asset row
/// lock `texture` proves; correctness never depends on it.
///
/// A new entry is dated by `clock` read under that lock. The locking reads
/// after the insert only report which row won; no time is read for them. A
/// model change of another asset of the owner holds the same owner lock
/// while it rewrites its entry's fingerprint, so it serializes with this
/// insert instead of meeting it at the `(user_id, fingerprint)` index.
pub async fn collect_or_find_duplicate<C: InTransaction>(
    db: &C,
    texture: &Locked<'_, TextureAsset>,
    display_name: Option<&str>,
    clock: &TxnClock,
) -> Result<CollectOutcome> {
    let now = clock.now(texture)?;
    if let Some(entry) = find_by_texture(db, texture.id).await? {
        return Ok(CollectOutcome::Collected {
            entry,
            inserted: false,
        });
    }
    wardrobe_item::Entity::insert(new_entry(texture, display_name, now))
        .on_conflict(
            OnConflict::new()
                .do_nothing_on([wardrobe_item::Column::Id])
                .to_owned(),
        )
        .exec_without_returning(db)
        .await
        .map_err(AsterError::from)?;
    // Locking reads observe the latest committed rows: under MySQL
    // REPEATABLE READ a plain read would reuse the transaction's snapshot and
    // could miss the conflicting entry that just won.
    if let Some(entry) = wardrobe_item::Entity::find()
        .filter(wardrobe_item::Column::TextureId.eq(texture.id))
        .one_for_update(db)
        .await
        .map_err(AsterError::from)?
        .into_option()
        .map(Locked::into_row)
    {
        return Ok(CollectOutcome::Collected {
            entry,
            inserted: true,
        });
    }
    wardrobe_item::Entity::find()
        .filter(wardrobe_item::Column::UserId.eq(texture.user_id))
        .filter(wardrobe_item::Column::Fingerprint.eq(wardrobe_fingerprint(texture)))
        .one_for_update(db)
        .await
        .map_err(AsterError::from)?
        .into_option()
        .map(|entry| CollectOutcome::Duplicate(entry.into_row()))
        .ok_or_else(|| {
            AsterError::record_not_found(format!(
                "wardrobe entry conflicting with texture #{} disappeared",
                texture.id
            ))
        })
}

/// Re-derives the entry's fingerprint after the asset's player model
/// changed. Grandfathered duplicates (NULL fingerprint) stay exempt. A
/// collision with another entry of the same owner fails with a classified
/// `UniqueConstraint` error.
pub async fn refresh_fingerprint<T: aster_forge_db::transaction::InTransaction>(
    txn: &T,
    texture: &TextureAsset,
) -> Result<()> {
    // One statement per key in key order (AsterForge #543): this and `delete_for_texture` both
    // write several rows of this table, so they must take the rows in one order. Grandfathered
    // NULL fingerprints stay exempt, checked again under each row lock.
    let null_fingerprint = wardrobe_item::Column::Fingerprint.is_not_null();
    let updated = aster_forge_db::lock::KeyOrdered::rows(
        wardrobe_item::Entity::find()
            .filter(wardrobe_item::Column::TextureId.eq(texture.id))
            .filter(null_fingerprint.clone()),
    )
    .recheck(sea_orm::Condition::all().add(null_fingerprint))
    .update(txn, |update| {
        update.col_expr(
            wardrobe_item::Column::Fingerprint,
            sea_orm::sea_query::Expr::value(wardrobe_fingerprint(texture)),
        )
    })
    .await
    .map_err(AsterError::from)?;
    Ok(())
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
pub async fn delete_for_texture<T: aster_forge_db::transaction::InTransaction>(
    txn: &T,
    texture_id: i64,
) -> Result<()> {
    // One statement per key in key order (AsterForge #543), matching
    // `refresh_fingerprint`'s writes to the same rows.
    aster_forge_db::lock::KeyOrdered::rows(
        wardrobe_item::Entity::find().filter(wardrobe_item::Column::TextureId.eq(texture_id)),
    )
    .delete(txn)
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
