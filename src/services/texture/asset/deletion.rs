//! Texture deletion across wardrobe, profiles, and hash-level admin cleanup.
//!
//! This module is the only place that executes `minecraft_texture_repo`
//! deletion statements; every route (profile unbind, wardrobe delete,
//! library delete, unreferenced-asset cleanup, admin
//! hash cleanup) funnels through the functions here so the storage and
//! cache invalidation side effects cannot be forgotten on a new path.

use crate::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
    texture_library_round_repo, wardrobe_item_repo,
};
use crate::errors::Result;
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState};
use crate::services::texture::shared::{
    invalidate_profile_texture_caches, invalidate_profile_texture_caches_for_bindings,
    invalidate_texture_asset_caches, is_valid_texture_hash,
};
use crate::services::user;
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::{permission::capability, yggdrasil::MinecraftTextureType};

use crate::services::texture::asset::maintenance::cleanup_texture_blob_if_unreferenced;

use crate::services::texture::*;

/// Eligibility policy checked on the locked asset inside deletion's transaction.
pub(in crate::services::texture) enum AssetDeletionGuard {
    /// Only uncollected and unequipped assets may be collected automatically.
    Unreferenced,
    /// Registration maintenance may remove duplicate assets after rebinding.
    Unbound,
    /// The caller owns a collected wardrobe asset.
    OwnedWardrobe(i64),
    /// Administrator explicitly deletes a collected wardrobe asset.
    AdminWardrobe,
}

/// Deletes exactly one eligible logical asset with all referencing rows. The
/// snapshots are invalidated before propagating errors, including an unknown
/// commit result. Blob cleanup is a separate persistent lifecycle operation.
pub(in crate::services::texture) async fn delete_asset<S>(
    state: &S,
    texture_id: i64,
    guard: AssetDeletionGuard,
    reason: &'static str,
) -> std::result::Result<
    Option<(
        minecraft_texture_repo::TextureAsset,
        Vec<minecraft_profile_texture_repo::ProfileTexture>,
    )>,
    TextureError,
>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let mut snapshot = None;
    let mut bindings = Vec::new();
    let outcome = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<bool> {
            let Some(texture) = minecraft_texture_repo::lock_by_id(txn, texture_id).await? else {
                return Ok(false);
            };
            let wardrobe = wardrobe_item_repo::exists_for_texture(txn, texture_id).await?;
            match guard {
                AssetDeletionGuard::OwnedWardrobe(user_id)
                    if texture.user_id != user_id || !wardrobe =>
                {
                    return Ok(false);
                }
                AssetDeletionGuard::AdminWardrobe if !wardrobe => return Ok(false),
                AssetDeletionGuard::Unreferenced if wardrobe => return Ok(false),
                _ => {}
            }
            bindings = minecraft_profile_texture_repo::list_by_texture_id(txn, texture_id).await?;
            if matches!(
                guard,
                AssetDeletionGuard::Unbound | AssetDeletionGuard::Unreferenced
            ) && !bindings.is_empty()
            {
                return Ok(false);
            }
            snapshot = Some(texture);
            wardrobe_item_repo::delete_for_texture(txn, texture_id).await?;
            texture_library_round_repo::delete_for_texture(txn, texture_id).await?;
            minecraft_texture_repo::delete_by_id_admin(txn, texture_id).await?;
            Ok(true)
        },
    )
    .await;
    if let Some(texture) = snapshot.as_ref() {
        invalidate_profile_texture_caches_for_bindings(state, &bindings).await;
        invalidate_texture_asset_caches(state, texture).await;
    }
    if !outcome.map_err(TextureError::from)? {
        return Ok(None);
    }
    let Some(texture) = snapshot else {
        return Ok(None);
    };
    cleanup_texture_blob_if_unreferenced(state, texture.blob_id, reason).await;
    Ok(Some((texture, bindings)))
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
        if let Err(error) = delete_asset(
            state,
            texture.texture.id,
            AssetDeletionGuard::Unreferenced,
            "texture delete",
        )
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
        if let Err(error) = delete_asset(
            state,
            texture.texture.id,
            AssetDeletionGuard::Unreferenced,
            "admin texture delete",
        )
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
    let mut affected_assets = Vec::new();
    let mut affected_bindings = Vec::new();
    let outcome = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<Vec<DeletedMinecraftTexture>> {
            let rows = minecraft_texture_repo::list_by_hash(txn, hash).await?;
            for row in rows {
                if let Some(texture) = minecraft_texture_repo::lock_by_id(txn, row.id).await? {
                    affected_assets.push(texture);
                }
            }
            let mut deleted = Vec::new();
            for texture in &affected_assets {
                let bindings =
                    minecraft_profile_texture_repo::list_by_texture_id(txn, texture.id).await?;
                for binding in bindings {
                    let profile =
                        minecraft_profile_repo::find_by_id(txn, binding.binding.profile_id).await?;
                    affected_bindings.push(binding.clone());
                    deleted.push(DeletedMinecraftTexture {
                        texture: binding,
                        profile,
                    });
                }
                wardrobe_item_repo::delete_for_texture(txn, texture.id).await?;
                texture_library_round_repo::delete_for_texture(txn, texture.id).await?;
                minecraft_texture_repo::delete_by_id_admin(txn, texture.id).await?;
            }
            Ok(deleted)
        },
    )
    .await;
    // Always invalidate the snapshots, including unknown commit outcomes.
    invalidate_profile_texture_caches_for_bindings(state, &affected_bindings).await;
    for texture in &affected_assets {
        invalidate_texture_asset_caches(state, texture).await;
    }
    let deleted = outcome.map_err(TextureError::from)?;
    for texture in &affected_assets {
        cleanup_texture_blob_if_unreferenced(state, texture.blob_id, "hash texture delete").await;
    }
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
        if let Err(error) = delete_asset(
            state,
            deleted_texture.texture.id,
            AssetDeletionGuard::Unreferenced,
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
