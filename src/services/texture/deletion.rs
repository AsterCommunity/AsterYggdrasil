//! Texture deletion across wardrobe, profiles, and hash-level admin cleanup.
//!
//! This module is the only place that executes `minecraft_texture_repo`
//! deletion statements; every route (profile unbind, wardrobe delete,
//! library delete, moderation reject, unreferenced-asset cleanup, admin
//! hash cleanup) funnels through the functions here so the storage and
//! cache invalidation side effects cannot be forgotten on a new path.

use super::shared::{
    invalidate_profile_texture_caches, invalidate_profile_texture_caches_for_bindings,
    invalidate_texture_asset_caches, is_valid_texture_hash,
};
use crate::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
    texture_library_round_repo, wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState};
use crate::services::user;
use aster_yggdrasil_model::entities::{minecraft_profile, minecraft_texture};
use aster_yggdrasil_model::types::{permission::capability, yggdrasil::MinecraftTextureType};
use sea_orm::ConnectionTrait;

use self::maintenance::cleanup_texture_blob_if_unreferenced;

use super::*;

/// Transaction-core of the user gateway: validates ownership, then removes
/// the wardrobe entry, the library entry, and the asset row inside `txn`.
/// Returns `None` when the texture does not exist or belongs to a different
/// user. Profile bindings are removed by the FK cascade when the asset row
/// goes; the returned snapshot exists so caches can be invalidated after
/// commit.
async fn delete_texture_asset_by_id_for_user_in_txn<C: ConnectionTrait>(
    txn: &C,
    texture_id: i64,
    user_id: i64,
) -> Result<
    Option<(
        minecraft_texture::Model,
        Vec<minecraft_profile_texture_repo::ProfileTexture>,
    )>,
> {
    // Lock the asset row before snapshotting: a concurrent profile binding
    // insert waits on this row's FK check, so a binding committed after our
    // snapshot can no longer be silently cascade-deleted while our cache
    // invalidation only covers the snapshotted bindings.
    if minecraft_texture_repo::lock_by_id(txn, texture_id)
        .await?
        .is_none()
    {
        return Ok(None);
    };
    let Some(texture) =
        minecraft_texture_repo::find_by_id_for_user(txn, texture_id, user_id).await?
    else {
        return Ok(None);
    };
    // Explicit rows referencing the asset (wardrobe entry, library entry)
    // must go before the asset row: both FKs on texture_id are restrictive.
    wardrobe_item_repo::delete_for_texture(txn, texture.id).await?;
    texture_library_round_repo::delete_for_texture(txn, texture.id).await?;
    let deleted_bindings =
        minecraft_profile_texture_repo::list_by_texture_id(txn, texture.id).await?;
    let Some(deleted) =
        minecraft_texture_repo::delete_by_id_for_user(txn, texture.id, user_id).await?
    else {
        // Unreachable after the ownership check; kept for safety.
        return Ok(None);
    };
    Ok(Some((deleted, deleted_bindings)))
}

/// Deletes an unreferenced texture asset row when its last profile binding is
/// gone. Wardrobe items are exempt: they are user collections, not profile
/// state, and are removed only through explicit wardrobe deletion. The
/// wardrobe-membership and binding checks run inside the same writer
/// transaction as the deletion, so a wardrobe entry created in the
/// check-to-delete window is visible here and the cleanup skips instead of
/// destroying it.
pub(super) async fn cleanup_texture_asset_if_unreferenced<S>(
    state: &S,
    texture: &minecraft_texture::Model,
    reason: &'static str,
) -> std::result::Result<(), TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let deleted = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Lock the asset row before the reference checks: a concurrent
        // wardrobe insert's FK check must wait on this lock, so it can
        // no longer commit a new entry between our checks and the
        // deletion (which would silently swallow the fresh entry).
        if minecraft_texture_repo::lock_by_id(txn, texture.id)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        if wardrobe_item_repo::find_by_texture(txn, texture.id)
            .await?
            .is_some()
        {
            tracing::debug!(
                texture_id = texture.id,
                reason,
                "skipping wardrobe texture asset cleanup"
            );
            return Ok(None);
        }
        let binding_count =
            minecraft_profile_texture_repo::count_by_texture_id(txn, texture.id).await?;
        if binding_count != 0 {
            tracing::debug!(
                texture_id = texture.id,
                ref_count = binding_count,
                reason,
                "skipping texture asset cleanup because it is still bound"
            );
            return Ok(None);
        }
        delete_texture_asset_by_id_for_user_in_txn(txn, texture.id, texture.user_id).await
    })
    .await
    .map_err(TextureError::from)?;
    if let Some((deleted, deleted_bindings)) = deleted {
        cleanup_texture_blob_if_unreferenced(state, &deleted.storage_key, reason).await;
        invalidate_profile_texture_caches_for_bindings(state, &deleted_bindings).await;
        invalidate_texture_asset_caches(state, &deleted).await;
    }
    Ok(())
}

/// Maintenance variant of the user gateway: deletes the texture asset row
/// **only if it has no profile bindings**, checked on the locked row inside
/// the transaction. Used by the legacy registration sweep so a binding that
/// committed while the outer caller was deciding can never be silently
/// cascade-deleted with the asset. Returns `None` when the texture does not
/// exist, and `Some(false)` when it is still bound (nothing was deleted).
pub(super) async fn delete_texture_asset_if_unbound<S>(
    state: &S,
    texture_id: i64,
    reason: &'static str,
) -> std::result::Result<Option<bool>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let outcome = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<
            Option<(
                minecraft_texture::Model,
                Vec<minecraft_profile_texture_repo::ProfileTexture>,
            )>,
        > {
            let Some(texture) = minecraft_texture_repo::lock_by_id(txn, texture_id).await? else {
                return Ok(None);
            };
            if minecraft_profile_texture_repo::count_by_texture_id(txn, texture_id).await? != 0 {
                return Ok(None);
            }
            // No profile bindings: clear the referencing rows and the asset
            // row itself (same order and side effects as the user gateway).
            delete_texture_asset_by_id_for_user_in_txn(txn, texture_id, texture.user_id).await
        },
    )
    .await
    .map_err(TextureError::from)?;
    let Some((deleted, bindings)) = outcome else {
        tracing::debug!(
            texture_id,
            reason,
            "skipped duplicate texture asset removal"
        );
        return Ok(Some(false));
    };
    // Post-commit cleanup for the removal this call actually committed: a
    // read request between the sweep and this point may have re-filled the
    // caches with the now-deleted asset.
    cleanup_texture_blob_if_unreferenced(state, &deleted.storage_key, reason).await;
    invalidate_profile_texture_caches_for_bindings(state, &bindings).await;
    invalidate_texture_asset_caches(state, &deleted).await;
    tracing::debug!(
        texture_id,
        reason,
        "removed unbound duplicate texture asset"
    );
    Ok(Some(true))
}

/// Wardrobe-entry variant of the user gateway: additionally requires
/// wardrobe membership, checked on the **locked** asset row inside the
/// transaction. The wardrobe delete endpoint must not hard-delete an asset
/// that is only profile-bound (the generic gateway's cascade would destroy
/// those bindings); maintenance sweeps that must remove unregistered
/// duplicates use [`delete_texture_asset_if_unbound`] instead. Returns
/// `None` when the texture does not exist, belongs to a different user, or
/// has no wardrobe entry (no mutation in any of those cases).
pub(super) async fn delete_wardrobe_texture_asset_by_id_for_user<S>(
    state: &S,
    texture_id: i64,
    user_id: i64,
    reason: &'static str,
) -> std::result::Result<
    Option<(
        minecraft_texture::Model,
        Vec<minecraft_profile_texture_repo::ProfileTexture>,
    )>,
    TextureError,
>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let Some((deleted, deleted_bindings)) = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<
            Option<(
                minecraft_texture::Model,
                Vec<minecraft_profile_texture_repo::ProfileTexture>,
            )>,
        > {
            // Membership is required on the locked row: a legacy
            // profile-only texture surfaces as NotFound here instead of
            // being cascade-deleted with its bindings.
            if minecraft_texture_repo::lock_by_id(txn, texture_id)
                .await?
                .filter(|texture| texture.user_id == user_id)
                .is_none()
            {
                return Ok(None);
            };
            if wardrobe_item_repo::find_by_texture(txn, texture_id)
                .await?
                .is_none()
            {
                return Ok(None);
            };
            delete_texture_asset_by_id_for_user_in_txn(txn, texture_id, user_id).await
        },
    )
    .await
    .map_err(TextureError::from)?
    else {
        return Ok(None);
    };
    cleanup_texture_blob_if_unreferenced(state, &deleted.storage_key, reason).await;
    invalidate_profile_texture_caches_for_bindings(state, &deleted_bindings).await;
    invalidate_texture_asset_caches(state, &deleted).await;
    Ok(Some((deleted, deleted_bindings)))
}

/// Admin gateway: deletes a texture asset row together with its wardrobe
/// entry, library entry, and profile bindings in one writer transaction, then
/// cleans up the storage blob when the storage key loses its last reference
/// and invalidates both cache layers. Returns `None` when the row does not
/// exist (with no mutation — nothing is deleted for an unknown id).
pub(super) async fn delete_texture_asset_admin<S>(
    state: &S,
    texture_id: i64,
    reason: &'static str,
) -> std::result::Result<Option<(minecraft_texture::Model, usize)>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let Some((deleted, deleted_bindings)) = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> crate::errors::Result<
            Option<(
                minecraft_texture::Model,
                Vec<minecraft_profile_texture_repo::ProfileTexture>,
            )>,
        > {
            // Lock the asset row before snapshotting the bindings: a
            // concurrent binding insert waits on this row's FK check, so it
            // can no longer commit a binding that the asset-row cascade
            // would silently destroy while the returned count and cache
            // invalidation only cover the snapshot.
            if minecraft_texture_repo::lock_by_id(txn, texture_id)
                .await?
                .is_none()
            {
                return Ok(None);
            };
            // The admin library view only hard-deletes wardrobe-collected
            // assets: require wardrobe membership so a profile-only texture
            // surfaces as NotFound instead of being deleted along with its
            // bindings.
            if wardrobe_item_repo::find_by_texture(txn, texture_id)
                .await?
                .is_none()
            {
                return Ok(None);
            }
            // Explicit rows referencing the asset (wardrobe entry, library
            // entry) and the profile bindings must go before the asset row:
            // the wardrobe/library FKs on texture_id are restrictive.
            wardrobe_item_repo::delete_for_texture(txn, texture_id).await?;
            texture_library_round_repo::delete_for_texture(txn, texture_id).await?;
            let deleted_bindings =
                minecraft_profile_texture_repo::delete_by_texture_id(txn, texture_id).await?;
            let Some(deleted) = minecraft_texture_repo::delete_by_id_admin(txn, texture_id).await?
            else {
                // Unreachable after the find above; kept for safety.
                return Ok(None);
            };
            Ok(Some((deleted, deleted_bindings)))
        },
    )
    .await
    .map_err(TextureError::from)?
    else {
        return Ok(None);
    };
    let deleted_binding_count = deleted_bindings.len();
    cleanup_texture_blob_if_unreferenced(state, &deleted.storage_key, reason).await;
    invalidate_profile_texture_caches_for_bindings(state, &deleted_bindings).await;
    invalidate_texture_asset_caches(state, &deleted).await;
    Ok(Some((deleted, deleted_binding_count)))
}

/// Removes a texture binding of `texture_type` from the profile after checking
/// the user's ban status and the profile's `uploadable_textures` allowlist.
/// Returns the deleted binding, or `None` when the profile has no such
/// texture. Unreferenced blob storage and caches are cleaned up on deletion.
pub async fn delete_texture<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture_type: MinecraftTextureType,
) -> std::result::Result<Option<minecraft_profile_texture_repo::ProfileTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    user::ban::ensure_user_not_banned(state, profile.user_id, capability::texture::UPLOAD)
        .await
        .map_err(TextureError::from)?;
    user::ban::ensure_user_not_banned(state, profile.user_id, capability::profile::MANAGE)
        .await
        .map_err(TextureError::from)?;
    tracing::debug!(
        profile_id = profile.id,
        texture_type = ?texture_type,
        "deleting profile texture"
    );
    ensure_upload_allowed(profile, texture_type)?;
    let deleted = minecraft_profile_texture_repo::delete_for_profile(
        state.writer_db(),
        profile.id,
        texture_type,
    )
    .await
    .map_err(TextureError::from)?;
    if let Some(texture) = deleted.as_ref() {
        if let Err(error) =
            cleanup_texture_asset_if_unreferenced(state, &texture.texture, "texture delete").await
        {
            tracing::warn!(?error, "unreferenced texture asset cleanup failed");
        }
        invalidate_texture_asset_caches(state, &texture.texture).await;
    }
    if deleted.is_some() {
        invalidate_profile_texture_caches(state, profile.id).await;
    }
    tracing::debug!(
        profile_id = profile.id,
        texture_type = ?texture_type,
        deleted = deleted.is_some(),
        "profile texture delete completed"
    );
    Ok(deleted)
}

/// Same as [`delete_texture`], but wraps the deleted binding together with the
/// owning profile into a [`DeletedMinecraftTexture`].
pub async fn delete_texture_for_profile<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture_type: MinecraftTextureType,
) -> std::result::Result<Option<DeletedMinecraftTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let deleted = delete_texture(state, profile, texture_type).await?;
    Ok(deleted.map(|texture| DeletedMinecraftTexture {
        texture,
        profile: profile.clone(),
    }))
}

/// Deletes a profile texture without enforcing the ban checks and the
/// `uploadable_textures` allowlist; intended for administrative deletion paths.
pub async fn delete_texture_for_profile_unchecked<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture_type: MinecraftTextureType,
) -> std::result::Result<Option<DeletedMinecraftTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    tracing::debug!(
        profile_id = profile.id,
        texture_type = ?texture_type,
        "deleting profile texture without upload permission check"
    );
    let deleted = minecraft_profile_texture_repo::delete_for_profile(
        state.writer_db(),
        profile.id,
        texture_type,
    )
    .await
    .map_err(TextureError::from)?;
    if let Some(texture) = deleted.as_ref() {
        if let Err(error) =
            cleanup_texture_asset_if_unreferenced(state, &texture.texture, "admin texture delete")
                .await
        {
            tracing::warn!(?error, "unreferenced texture asset cleanup failed");
        }
        invalidate_texture_asset_caches(state, &texture.texture).await;
    }
    if deleted.is_some() {
        invalidate_profile_texture_caches(state, profile.id).await;
    }
    tracing::debug!(
        profile_id = profile.id,
        texture_type = ?texture_type,
        deleted = deleted.is_some(),
        "unchecked profile texture delete completed"
    );
    Ok(deleted.map(|texture| DeletedMinecraftTexture {
        texture,
        profile: profile.clone(),
    }))
}

/// Deletes every profile texture binding that references the given SHA-256
/// hash, plus the underlying texture assets with that hash. Invalid hashes
/// return an empty result without touching storage. Used for hash-level admin
/// cleanup (e.g. after a library texture is removed).
pub async fn delete_textures_by_hash<S>(
    state: &S,
    hash: &str,
) -> std::result::Result<Vec<DeletedMinecraftTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    if !is_valid_texture_hash(hash) {
        tracing::debug!(hash, "delete textures by hash skipped invalid hash");
        return Ok(Vec::new());
    }
    tracing::debug!(hash, "deleting textures by hash");
    let textures = minecraft_profile_texture_repo::list_by_hash(state.reader_db(), hash)
        .await
        .map_err(TextureError::from)?;
    let mut deleted = Vec::new();
    for texture in textures {
        let profile =
            minecraft_profile_repo::find_by_id(state.reader_db(), texture.binding.profile_id)
                .await
                .map_err(TextureError::from)?;
        let Some(deleted_texture) = minecraft_profile_texture_repo::delete_for_profile(
            state.writer_db(),
            profile.id,
            texture.binding.texture_type,
        )
        .await
        .map_err(TextureError::from)?
        else {
            continue;
        };
        if let Err(error) = cleanup_texture_asset_if_unreferenced(
            state,
            &deleted_texture.texture,
            "hash texture delete",
        )
        .await
        {
            tracing::warn!(?error, "unreferenced texture asset cleanup failed");
        }
        invalidate_profile_texture_caches(state, profile.id).await;
        invalidate_texture_asset_caches(state, &deleted_texture.texture).await;
        deleted.push(DeletedMinecraftTexture {
            texture: deleted_texture,
            profile,
        });
    }
    // Drop the referencing rows (wardrobe entries, rounds, profile
    // bindings) and the asset rows in one transaction. Every asset row is
    // locked BEFORE its bindings are snapshotted, so a binding committed
    // after the outer replica read is either visible in this transaction's
    // snapshot (and its caches get invalidated) or — if it commits after
    // the lock — fails loudly on the foreign key instead of being silently
    // cascade-deleted.
    let (deleted_assets, late_bindings) = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> crate::errors::Result<(
            Vec<minecraft_texture::Model>,
            Vec<minecraft_profile_texture_repo::ProfileTexture>,
        )> {
            let rows = minecraft_texture_repo::list_by_hash(txn, hash).await?;
            let mut texture_ids = Vec::with_capacity(rows.len());
            for texture in &rows {
                minecraft_texture_repo::lock_by_id(txn, texture.id).await?;
                texture_ids.push(texture.id);
            }
            let mut late_bindings = Vec::new();
            for texture_id in &texture_ids {
                late_bindings.extend(
                    minecraft_profile_texture_repo::list_by_texture_id(txn, *texture_id).await?,
                );
            }
            wardrobe_item_repo::delete_all_for_hash(txn, hash).await?;
            texture_library_round_repo::delete_all_for_hash(txn, hash).await?;
            let deleted_assets = minecraft_texture_repo::delete_by_hash(txn, hash).await?;
            Ok((deleted_assets, late_bindings))
        },
    )
    .await
    .map_err(TextureError::from)?;
    for texture in &deleted_assets {
        cleanup_texture_blob_if_unreferenced(state, &texture.storage_key, "hash texture delete")
            .await;
        invalidate_texture_asset_caches(state, texture).await;
    }
    for binding in late_bindings {
        invalidate_profile_texture_caches_for_bindings(state, &[binding]).await;
    }
    tracing::debug!(
        hash,
        deleted_bindings = deleted.len(),
        "delete textures by hash completed"
    );
    Ok(deleted)
}

/// Deletes every texture binding on the profile (all texture types), cleaning
/// up unreferenced blobs and caches. Returns the bindings that were removed.
pub async fn delete_all_textures_for_profile<S>(
    state: &S,
    profile: &minecraft_profile::Model,
) -> std::result::Result<Vec<minecraft_profile_texture_repo::ProfileTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    tracing::debug!(profile_id = profile.id, "deleting all textures for profile");
    let textures = minecraft_profile_texture_repo::list_by_profile(state.reader_db(), profile.id)
        .await
        .map_err(TextureError::from)?;
    let mut deleted = Vec::new();
    for texture in textures {
        let Some(deleted_texture) = minecraft_profile_texture_repo::delete_for_profile(
            state.writer_db(),
            profile.id,
            texture.binding.texture_type,
        )
        .await
        .map_err(TextureError::from)?
        else {
            continue;
        };
        if let Err(error) = cleanup_texture_asset_if_unreferenced(
            state,
            &deleted_texture.texture,
            "profile texture delete",
        )
        .await
        {
            tracing::warn!(?error, "unreferenced texture asset cleanup failed");
        }
        invalidate_texture_asset_caches(state, &deleted_texture.texture).await;
        deleted.push(deleted_texture);
    }
    if !deleted.is_empty() {
        invalidate_profile_texture_caches(state, profile.id).await;
    }
    tracing::debug!(
        profile_id = profile.id,
        deleted = deleted.len(),
        "deleted all textures for profile"
    );
    Ok(deleted)
}

pub(super) fn validate_texture_dimensions(
    texture_type: MinecraftTextureType,
    width: u32,
    height: u32,
) -> Result<()> {
    let valid = match texture_type {
        MinecraftTextureType::Skin => {
            is_multiple_texture_size(width, height, 64, 32)
                || is_multiple_texture_size(width, height, 64, 64)
        }
        MinecraftTextureType::Cape => {
            is_multiple_texture_size(width, height, 64, 32)
                || is_multiple_texture_size(width, height, 22, 17)
        }
    };
    if !valid {
        return Err(AsterError::validation_error(format!(
            "invalid {} texture dimensions: {}x{}",
            texture_type.as_str(),
            width,
            height
        )));
    }
    Ok(())
}

pub(super) fn is_multiple_texture_size(
    width: u32,
    height: u32,
    unit_width: u32,
    unit_height: u32,
) -> bool {
    width >= unit_width
        && height >= unit_height
        && width.is_multiple_of(unit_width)
        && height.is_multiple_of(unit_height)
        && width / unit_width == height / unit_height
}
