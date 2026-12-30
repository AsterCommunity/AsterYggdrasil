//! Texture deletion across wardrobe, profiles, and hash-level admin cleanup.
//!
//! This module is the only place that executes `minecraft_texture_repo`
//! deletion statements; every route (profile unbind, wardrobe delete,
//! library delete, unreferenced-asset cleanup, admin
//! hash cleanup, account deletion) funnels through the functions here so the
//! storage and cache invalidation side effects cannot be forgotten on a new
//! path.
//!
//! Every operation has an `*_on(txn, effects, ..)` form that composes into a
//! caller's transaction (profile and account deletion) and records its cache
//! invalidations and blob releases in [`CommitEffects`]; the standalone forms
//! run it inside Forge's [`with_transaction_effects`] boundary.

use crate::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
    wardrobe_item_repo,
};
use crate::errors::Result;
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::commit_effects::CommitEffects;
use crate::services::texture::shared::is_valid_texture_hash;
use crate::services::user::{self, ResourceWriter};
use aster_forge_db::clock::{TxnClock, WaitBound};
use aster_forge_db::transaction::{InTransaction, with_transaction_effects};
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::{permission::capability, yggdrasil::MinecraftTextureType};

use crate::services::texture::*;

/// What a reading taken outside an asset's lock may wait for: the locks other transactions
/// hold on the same asset rows.
pub(crate) const TEXTURE_TRANSACTIONS: WaitBound =
    WaitBound::RowLocksOf("a texture asset transaction");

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
    /// The owning account is being deleted: every asset it owns goes, whether
    /// collected, equipped, or a retained historical row.
    OwnerDeletion(i64),
}

/// A deleted logical asset together with the profile bindings removed with it.
pub(in crate::services::texture) type DeletedAsset = (
    minecraft_texture_repo::TextureAsset,
    Vec<minecraft_profile_texture_repo::ProfileTexture>,
);

/// Deletes exactly one eligible logical asset with all referencing rows inside
/// the caller's transaction, recording the cache invalidations and the blob
/// release in `effects`. Returns `None` when the asset is gone or the guard
/// rejects it.
pub(in crate::services::texture) async fn delete_asset_on(
    txn: &impl InTransaction,
    effects: &mut CommitEffects,
    texture_id: i64,
    guard: AssetDeletionGuard,
    reason: &'static str,
    clock: &TxnClock,
) -> Result<Option<DeletedAsset>> {
    let Some(texture) = minecraft_texture_repo::lock_by_id(txn, texture_id).await? else {
        return Ok(None);
    };
    let now = clock.now(&texture)?;
    let wardrobe = wardrobe_item_repo::exists_for_texture(txn, texture_id).await?;
    match guard {
        AssetDeletionGuard::OwnedWardrobe(user_id) if texture.user_id != user_id || !wardrobe => {
            return Ok(None);
        }
        AssetDeletionGuard::OwnerDeletion(user_id) if texture.user_id != user_id => {
            return Ok(None);
        }
        AssetDeletionGuard::AdminWardrobe if !wardrobe => return Ok(None),
        AssetDeletionGuard::Unreferenced if wardrobe => return Ok(None),
        AssetDeletionGuard::OwnedWardrobe(_)
        | AssetDeletionGuard::OwnerDeletion(_)
        | AssetDeletionGuard::AdminWardrobe
        | AssetDeletionGuard::Unbound
        | AssetDeletionGuard::Unreferenced => {}
    }
    let bindings = minecraft_profile_texture_repo::list_by_texture_id(txn, texture_id).await?;
    if matches!(
        guard,
        AssetDeletionGuard::Unbound | AssetDeletionGuard::Unreferenced
    ) && !bindings.is_empty()
    {
        return Ok(None);
    }
    wardrobe_item_repo::delete_for_texture(txn, texture_id).await?;
    // Review rounds and reports stay as moderation evidence: their texture
    // snapshot columns outlive the asset row and blob (#114).
    minecraft_texture_repo::delete_by_id_admin(txn, texture_id, now).await?;
    for binding in &bindings {
        effects.invalidate_profile_textures(binding.binding.profile_id);
    }
    effects.invalidate_texture_hash(&texture.hash);
    effects.cleanup_blob_after_commit(texture.blob_id, reason);
    Ok(Some((texture.into_row(), bindings)))
}

/// Deletes exactly one eligible logical asset in its own transaction. Caches
/// are invalidated even when the commit outcome is unknown; the blob is only
/// released after a confirmed commit (see [`CommitEffects`]).
pub(in crate::services::texture) async fn delete_asset<S>(
    state: &S,
    texture_id: i64,
    guard: AssetDeletionGuard,
    reason: &'static str,
) -> std::result::Result<Option<DeletedAsset>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| {
            delete_asset_on(txn, effects, texture_id, guard, reason, state.clock()).await
        },
    )
    .await
    .map_err(TextureError::from)
}

/// Clears one profile slot inside the caller's transaction and collects the
/// previously bound asset when nothing else references it.
///
/// The asset row is locked before the binding is removed, the same order the
/// asset gateway uses, so concurrent unbind and asset deletion cannot
/// deadlock on PostgreSQL/MySQL.
async fn unbind_profile_texture_on(
    txn: &impl InTransaction,
    effects: &mut CommitEffects,
    profile_id: i64,
    texture_type: MinecraftTextureType,
    reason: &'static str,
    clock: &TxnClock,
) -> Result<Option<minecraft_profile_texture_repo::ProfileTexture>> {
    let Some(current) =
        minecraft_profile_texture_repo::find_by_profile_and_type(txn, profile_id, texture_type)
            .await?
    else {
        return Ok(None);
    };
    minecraft_texture_repo::lock_by_id(txn, current.texture.id).await?;
    // Only the binding that was read is removed: if the slot was rebound in
    // between, nothing is unbound and the newer texture stays equipped.
    if !minecraft_profile_texture_repo::delete_binding_if_current(
        txn,
        profile_id,
        texture_type,
        current.texture.id,
    )
    .await?
    {
        return Ok(None);
    }
    delete_asset_on(
        txn,
        effects,
        current.texture.id,
        AssetDeletionGuard::Unreferenced,
        reason,
        clock,
    )
    .await?;
    effects.invalidate_texture_hash(&current.texture.hash);
    effects.invalidate_profile_textures(profile_id);
    Ok(Some(current))
}

async fn unbind_profile_texture<S>(
    state: &S,
    writer: ResourceWriter,
    profile: &minecraft_profile::Model,
    texture_type: MinecraftTextureType,
    reason: &'static str,
) -> std::result::Result<Option<minecraft_profile_texture_repo::ProfileTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            writer.ensure_in(txn, &[profile.user_id]).await?;
            unbind_profile_texture_on(
                txn,
                effects,
                profile.id,
                texture_type,
                reason,
                state.clock(),
            )
            .await
        },
    )
    .await
    .map_err(TextureError::from)
}

/// Removes a texture binding of `texture_type` from the profile after checking
/// the user's ban status and the global upload switches. Returns the deleted
/// binding, or `None` when the profile has no such texture. Unreferenced blob
/// storage and caches are cleaned up on deletion.
pub async fn delete_texture<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture_type: MinecraftTextureType,
) -> std::result::Result<Option<minecraft_profile_texture_repo::ProfileTexture>, TextureError>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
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
    let policy = state.runtime_config().yggdrasil();
    ensure_upload_allowed(&policy, texture_type)?;
    let deleted = unbind_profile_texture(
        state,
        ResourceWriter::Owner,
        profile,
        texture_type,
        "texture delete",
    )
    .await?;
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
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    let deleted = delete_texture(state, profile, texture_type).await?;
    Ok(deleted.map(|texture| DeletedMinecraftTexture {
        texture,
        profile: profile.clone(),
    }))
}

/// Deletes a profile texture without enforcing the ban checks and the global
/// upload switches; intended for administrative deletion paths. `staff` must be
/// allowed to manage the profile's owner, judged in the deletion's transaction.
pub async fn delete_texture_for_profile_unchecked<S>(
    state: &S,
    staff: aster_forge_auth::AccountId,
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
    let deleted = unbind_profile_texture(
        state,
        ResourceWriter::Staff(staff),
        profile,
        texture_type,
        "admin texture delete",
    )
    .await?;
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
/// cleanup (e.g. after a library texture is removed). `staff` must be allowed to manage every
/// owner of an asset with the hash, judged in the deletion's transaction: one it may not manage
/// refuses the whole deletion.
pub async fn delete_textures_by_hash<S>(
    state: &S,
    staff: aster_forge_auth::AccountId,
    hash: &str,
) -> std::result::Result<Vec<DeletedMinecraftTexture>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    if !is_valid_texture_hash(hash) {
        tracing::debug!(hash, "delete textures by hash skipped invalid hash");
        return Ok(Vec::new());
    }
    with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            let rows = minecraft_texture_repo::list_by_hash(txn, hash).await?;
            let owners: Vec<i64> = rows.iter().map(|row| row.user_id).collect();
            ResourceWriter::Staff(staff).ensure_in(txn, &owners).await?;
            let mut deleted = Vec::new();
            for row in rows {
                // A plain asset deletion: the hash cleanup removes every binding
                // and membership regardless of who owns or collected it.
                let Some((_, bindings)) = delete_asset_on(
                    txn,
                    effects,
                    row.id,
                    AssetDeletionGuard::OwnerDeletion(row.user_id),
                    "hash texture delete",
                    state.clock(),
                )
                .await?
                else {
                    continue;
                };
                for binding in bindings {
                    let profile =
                        minecraft_profile_repo::find_by_id(txn, binding.binding.profile_id).await?;
                    deleted.push(DeletedMinecraftTexture {
                        texture: binding,
                        profile,
                    });
                }
            }
            Ok(deleted)
        },
    )
    .await
    .map_err(TextureError::from)
}

/// Deletes every texture binding on the profile (all texture types) inside
/// the caller's transaction, collecting assets that become unreferenced.
/// Returns the bindings that were removed.
pub(crate) async fn delete_all_textures_for_profile_on(
    txn: &impl InTransaction,
    effects: &mut CommitEffects,
    profile_id: i64,
    clock: &TxnClock,
) -> Result<Vec<minecraft_profile_texture_repo::ProfileTexture>> {
    let mut deleted = Vec::new();
    for texture in minecraft_profile_texture_repo::list_by_profile(txn, profile_id).await? {
        if let Some(removed) = unbind_profile_texture_on(
            txn,
            effects,
            profile_id,
            texture.binding.texture_type,
            "profile texture delete",
            clock,
        )
        .await?
        {
            deleted.push(removed);
        }
    }
    tracing::debug!(
        profile_id,
        deleted = deleted.len(),
        "deleted all textures for profile"
    );
    Ok(deleted)
}

/// Counts of assets removed while deleting an account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DeletedUserAssets {
    /// Every logical asset the account owned.
    pub(crate) assets: usize,
    /// The subset that was collected in the account's wardrobe.
    pub(crate) wardrobe: usize,
}

/// Deletes every asset the account owns inside the caller's transaction:
/// wardrobe items, still-equipped assets, and retained historical rows alike.
///
/// The account's `ON DELETE CASCADE` on `minecraft_textures.user_id` would
/// otherwise remove the leftovers without decrementing their blob reference
/// counts, leaking the stored objects forever.
pub(crate) async fn delete_all_assets_for_user_on(
    txn: &impl InTransaction,
    effects: &mut CommitEffects,
    user_id: i64,
    clock: &TxnClock,
) -> Result<DeletedUserAssets> {
    let mut deleted = DeletedUserAssets::default();
    for texture_id in minecraft_texture_repo::list_ids_by_owner(txn, user_id).await? {
        let collected = wardrobe_item_repo::exists_for_texture(txn, texture_id).await?;
        if delete_asset_on(
            txn,
            effects,
            texture_id,
            AssetDeletionGuard::OwnerDeletion(user_id),
            "user delete",
            clock,
        )
        .await?
        .is_some()
        {
            deleted.assets = deleted.assets.saturating_add(1);
            if collected {
                deleted.wardrobe = deleted.wardrobe.saturating_add(1);
            }
        }
    }
    Ok(deleted)
}
