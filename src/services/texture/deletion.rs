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
    texture_library_entry_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState};
use crate::services::user;
use aster_yggdrasil_model::entities::{minecraft_profile, minecraft_texture};
use aster_yggdrasil_model::types::{permission::capability, yggdrasil::MinecraftTextureType};

use self::maintenance::cleanup_texture_blob_if_unreferenced;

use super::*;

/// The single gateway for deleting a texture asset row by id on behalf of a
/// user: snapshots the profile bindings, removes the row, cleans up the
/// storage blob when the storage key loses its last reference, and
/// invalidates both cache layers. Every texture deletion route must go
/// through here (or the hash-level admin cleanup) so cache invalidation
/// cannot be forgotten on a new path. Returns `None` when the texture does
/// not exist or belongs to a different user.
pub(super) async fn delete_texture_asset_by_id_for_user<S>(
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
    // Single transaction: ownership validation, wardrobe entry, profile
    // bindings, and the asset row all commit or roll back together, so a
    // failure can never leave a half-deleted asset (and no mutation ever
    // happens for another user's asset — ownership is checked first).
    let Some((deleted, deleted_bindings)) = crate::db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> crate::errors::Result<
            Option<(
                minecraft_texture::Model,
                Vec<minecraft_profile_texture_repo::ProfileTexture>,
            )>,
        > {
            let Some(texture) =
                minecraft_texture_repo::find_by_id_for_user(txn, texture_id, user_id).await?
            else {
                return Ok(None);
            };
            crate::db::repository::wardrobe_item_repo::delete_for_texture(txn, texture.id).await?;
            texture_library_entry_repo::delete_for_texture(txn, texture.id).await?;
            let deleted_bindings =
                minecraft_profile_texture_repo::list_by_texture_id(txn, texture.id).await?;
            let Some(deleted) =
                minecraft_texture_repo::delete_by_id_for_user(txn, texture.id, user_id).await?
            else {
                // Unreachable after the ownership check; kept for safety.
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
    cleanup_texture_blob_if_unreferenced(state, &deleted.storage_key, reason).await;
    invalidate_profile_texture_caches_for_bindings(state, &deleted_bindings).await;
    invalidate_texture_asset_caches(state, &deleted).await;
    Ok(Some((deleted, deleted_bindings)))
}

/// Deletes an unreferenced texture asset row when its last profile binding is
/// gone. Wardrobe items are exempt: they are user collections, not profile
/// state, and are removed only through explicit wardrobe deletion.
pub(super) async fn cleanup_texture_asset_if_unreferenced<S>(
    state: &S,
    texture: &minecraft_texture::Model,
    reason: &'static str,
) -> std::result::Result<(), TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    if crate::db::repository::wardrobe_item_repo::exists_for_texture(state.reader_db(), texture.id)
        .await?
    {
        tracing::debug!(
            texture_id = texture.id,
            reason,
            "skipping wardrobe texture asset cleanup"
        );
        return Ok(());
    }
    match minecraft_profile_texture_repo::count_by_texture_id(state.reader_db(), texture.id).await {
        Ok(0) => {
            if let Err(error) =
                delete_texture_asset_by_id_for_user(state, texture.id, texture.user_id, reason)
                    .await
            {
                tracing::warn!(
                    error = ?error,
                    texture_id = texture.id,
                    reason,
                    "failed to delete unreferenced texture asset"
                );
            }
        }
        Ok(ref_count) => {
            tracing::debug!(
                texture_id = texture.id,
                ref_count,
                reason,
                "skipping texture asset cleanup because it is still bound"
            );
        }
        Err(error) => {
            tracing::warn!(
                error = %error,
                texture_id = texture.id,
                reason,
                "failed to count profile texture bindings before cleanup"
            );
        }
    }
    Ok(())
}

/// Admin gateway: deletes a texture asset row together with its profile
/// bindings, then cleans up the storage blob when the storage key loses its
/// last reference and invalidates both cache layers. Returns `None` when the
/// row does not exist or is not a deletable wardrobe item, together with the
/// number of profile bindings that were removed with it.
pub(super) async fn delete_texture_asset_admin<S>(
    state: &S,
    texture_id: i64,
    reason: &'static str,
) -> std::result::Result<Option<(minecraft_texture::Model, usize)>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let deleted_bindings =
        minecraft_profile_texture_repo::delete_by_texture_id(state.writer_db(), texture_id)
            .await
            .map_err(|error| {
                eprintln!("ADMIN_GW: bindings failed: {error:?}");
                TextureError::from(error)
            })?;
    let deleted_binding_count = deleted_bindings.len();
    // Explicit rows referencing the asset (wardrobe entry, library entry)
    // must go before the asset row: both FKs on texture_id are restrictive.
    crate::db::repository::wardrobe_item_repo::delete_for_texture(state.writer_db(), texture_id)
        .await
        .map_err(|error| {
            eprintln!("ADMIN_GW: wardrobe entry delete failed: {error:?}");
            TextureError::from(error)
        })?;
    texture_library_entry_repo::delete_for_texture(state.writer_db(), texture_id)
        .await
        .map_err(|error| {
            eprintln!("ADMIN_GW: library entry delete failed: {error:?}");
            TextureError::from(error)
        })?;
    let Some(deleted) =
        minecraft_texture_repo::delete_wardrobe_by_id(state.writer_db(), texture_id)
            .await
            .map_err(|error| {
                eprintln!("ADMIN_GW: row failed: {error:?}");
                TextureError::from(error)
            })?
    else {
        return Ok(None);
    };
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
    // Drop wardrobe entries for remaining rows (library copies) before the
    // asset rows: the wardrobe_items FK on texture_id is restrictive.
    crate::db::repository::wardrobe_item_repo::delete_all_for_hash(state.writer_db(), hash)
        .await
        .map_err(TextureError::from)?;
    let deleted_assets = minecraft_texture_repo::delete_by_hash(state.writer_db(), hash)
        .await
        .map_err(TextureError::from)?;
    for texture in deleted_assets {
        cleanup_texture_blob_if_unreferenced(state, &texture.storage_key, "hash texture delete")
            .await;
        invalidate_texture_asset_caches(state, &texture).await;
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
