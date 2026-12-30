//! Cross-flow query and normalization helpers shared by library, report, and
//! wardrobe moderation flows.

pub(super) mod multipart;
pub(super) mod processing;
#[cfg(test)]
mod tests;

use crate::db::repository::{texture_library_round_repo, wardrobe_item_repo};
use crate::services::texture::asset::deletion;
use crate::services::texture::shared::{object_storage_key, temporary_processed_path};
use aster_forge_db::clock::WaitBound;

use crate::db::repository::{
    minecraft_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
};
use crate::errors::AsterError;
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::commit_effects::CommitEffects;
use crate::services::texture::shared::PNG_CONTENT_TYPE;
use crate::services::user as user_services;
use aster_forge_db::lock::Locked;
use aster_forge_db::transaction::with_transaction_effects;
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
};
use futures::StreamExt;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

use crate::services::texture::asset::maintenance::cleanup_texture_blob_if_unreferenced;

use crate::services::texture::validation::*;
use crate::services::texture::*;

/// Streams a multipart upload field into a temp file, enforcing
/// `max_upload_bytes` while writing so oversized payloads fail before hitting
/// the sanitizer.
pub async fn write_multipart_texture_field_to_file(
    field: &mut actix_multipart::Field,
    path: &Path,
    max_upload_bytes: u64,
) -> std::result::Result<(), TextureError> {
    tracing::debug!(
        max_upload_bytes,
        "writing multipart texture upload to temp file"
    );
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|error| {
            TextureError::with_detail(
                TextureErrorKind::Storage,
                format!("Failed to create upload temp dir: {error}"),
            )
        })?;
    }
    let mut file = tokio::fs::File::create(path).await.map_err(|error| {
        TextureError::with_detail(
            TextureErrorKind::Storage,
            format!("Failed to create upload temp file: {error}"),
        )
    })?;
    let mut written: u64 = 0;
    while let Some(chunk) = field.next().await {
        let chunk = chunk.map_err(|error| {
            TextureError::with_detail(
                TextureErrorKind::InvalidPng,
                format!("Invalid multipart file field: {error}"),
            )
        })?;
        let chunk_len =
            aster_forge_utils::numbers::usize_to_u64(chunk.len(), "texture upload chunk")
                .map_err(AsterError::from)
                .map_err(TextureError::from)?;
        written = written.checked_add(chunk_len).ok_or_else(|| {
            TextureError::with_detail(
                TextureErrorKind::InvalidDimensions,
                "Texture upload is too large.",
            )
        })?;
        if written > max_upload_bytes {
            return Err(TextureError::with_detail(
                TextureErrorKind::InvalidDimensions,
                format!("Texture upload exceeds {max_upload_bytes} bytes."),
            ));
        }
        file.write_all(&chunk).await.map_err(|error| {
            TextureError::with_detail(
                TextureErrorKind::Storage,
                format!("Failed to write upload temp file: {error}"),
            )
        })?;
    }
    tracing::debug!(written, "finished writing multipart texture upload");
    file.flush().await.map_err(|error| {
        TextureError::with_detail(
            TextureErrorKind::Storage,
            format!("Failed to flush upload temp file: {error}"),
        )
    })
}

/// Authenticates a Yggdrasil texture upload/delete request: the access token
/// must be active and have a selected profile, and that profile's UUID must
/// match the requested one. Returns the token and profile on success.
pub async fn authenticate_texture_access<S>(
    state: &S,
    access_token: &str,
    profile_uuid: &str,
) -> std::result::Result<
    (
        crate::services::yggdrasil::session_flow::LauncherSession,
        minecraft_profile::Model,
    ),
    TextureError,
>
where
    S: crate::runtime::SharedRuntimeState,
{
    tracing::debug!(profile_uuid, "authenticating texture upload access");
    let token = crate::services::yggdrasil::session_flow::launcher_session_for_protocol(
        state,
        access_token,
    )
    .await
    .map_err(|_| TextureError::new(TextureErrorKind::InvalidToken))?;
    let Some(selected_profile_id) = token.selected_profile_id() else {
        tracing::debug!(
            user_id = token.user_id(),
            "texture access rejected because token has no selected profile"
        );
        return Err(TextureError::new(TextureErrorKind::InvalidToken));
    };
    let profile = minecraft_profile_repo::find_by_id(state.reader_db(), selected_profile_id)
        .await
        .map_err(TextureError::from)?;
    if profile.uuid != profile_uuid {
        tracing::debug!(
            profile_id = profile.id,
            expected_profile_uuid = %profile.uuid,
            requested_profile_uuid = profile_uuid,
            "texture access rejected because profile uuid did not match selected token profile"
        );
        return Err(TextureError::new(TextureErrorKind::ForbiddenProfile));
    }
    tracing::debug!(
        user_id = token.user_id(),
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        "texture upload access authenticated"
    );
    Ok((token, profile))
}

/// Sanitizes, deduplicates, and binds an uploaded texture to the profile's
/// `texture_type` slot, replacing any previous binding and cleaning up the
/// orphaned asset. Checks ban status and the global upload switches first.
pub async fn store_texture<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture_type: MinecraftTextureType,
    texture_model: MinecraftTextureModel,
    source_path: PathBuf,
) -> std::result::Result<StoredTexture, TextureError>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    user_services::ban::ensure_user_not_banned(state, profile.user_id, capability::texture::UPLOAD)
        .await
        .map_err(TextureError::from)?;
    user_services::ban::ensure_user_not_banned(state, profile.user_id, capability::profile::MANAGE)
        .await
        .map_err(TextureError::from)?;
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        user_id = profile.user_id,
        texture_type = ?texture_type,
        texture_model = ?texture_model,
        "storing profile texture"
    );
    let policy = state.runtime_config().yggdrasil();
    ensure_upload_allowed(&policy, texture_type)?;
    let wardrobe_texture = store_or_reuse_wardrobe_texture(
        state,
        StoreTextureAssetInput {
            user_id: profile.user_id,
            texture_type,
            texture_model,
            source_path,
            display_name: None,
            cleanup_reason: "launcher texture wardrobe registration failure",
        },
    )
    .await?;
    // Same rule as the wardrobe bind path, judged the same way: identical
    // content reuses the existing texture row, so re-uploading a
    // library-withdrawn texture would re-arm the serving grant a takedown
    // removed. The verdict is read inside the binding transaction under the
    // texture row lock — every round write holds that lock — so a withdrawal
    // committing after the upload finished cannot slip between an outside
    // read and the write (review 2026-12-21 m7). New bindings stay refused
    // until resubmission; already-bound slots keep wearing.
    let outcome: std::result::Result<
        (
            minecraft_profile_texture_repo::ProfileTexture,
            Option<minecraft_profile_texture_repo::ProfileTexture>,
        ),
        TextureError,
    > = aster_forge_db::transaction::with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| {
            let Some(locked) = minecraft_texture_repo::lock_by_id(txn, wardrobe_texture.id).await?
            else {
                return Err(TextureError::with_detail(
                    TextureErrorKind::NotFound,
                    format!("wardrobe texture #{}", wardrobe_texture.id),
                ));
            };
            if texture_library_round_repo::latest_round_is_withdrawn(txn, wardrobe_texture.id)
                .await?
            {
                return Err(TextureError::with_detail(
                    TextureErrorKind::LibraryWithdrawn,
                    format!("wardrobe texture #{}", wardrobe_texture.id),
                ));
            }
            let previous = minecraft_profile_texture_repo::find_by_profile_and_type(
                txn,
                profile.id,
                texture_type,
            )
            .await?;
            let texture = minecraft_profile_texture_repo::upsert_for_profile(
                txn,
                minecraft_profile_texture_repo::UpsertMinecraftProfileTexture {
                    profile_id: profile.id,
                    texture_id: wardrobe_texture.id,
                    texture_type,
                },
                state
                    .clock()
                    .now(&locked)
                    .map_err(|error| TextureError::from(AsterError::from(error)))?,
            )
            .await
            .map_err(TextureError::from)?;
            // Cache invalidation rides the commit boundary (committed and
            // unknown alike), same as the wardrobe bind path.
            effects.invalidate_profile_textures(profile.id);
            effects.invalidate_texture_hash(&texture.texture.hash);
            if let Some(previous) = previous.as_ref()
                && previous.texture.id != texture.texture.id
            {
                effects.invalidate_texture_hash(&previous.texture.hash);
            }
            Ok((texture, previous))
        },
    )
    .await;
    let (texture, previous) = match outcome {
        Ok(pair) => pair,
        Err(error) => {
            // A refusal carries no write; every other failure (a vanished
            // bind target included) releases the just-stored asset when it
            // truly has no other reference. A reused wardrobe asset is
            // protected by its membership either way.
            if error.kind() != TextureErrorKind::LibraryWithdrawn
                && let Err(cleanup_error) = deletion::delete_asset(
                    state,
                    wardrobe_texture.id,
                    deletion::AssetDeletionGuard::Unreferenced,
                    "texture bind failure",
                )
                .await
            {
                tracing::warn!(?cleanup_error, "unreferenced texture asset cleanup failed");
            }
            return Err(error);
        }
    };

    if let Some(previous) = previous.as_ref()
        && previous.texture.id != texture.texture.id
        && let Err(cleanup_error) = deletion::delete_asset(
            state,
            previous.texture.texture.id,
            deletion::AssetDeletionGuard::Unreferenced,
            "texture reupload",
        )
        .await
    {
        tracing::warn!(?cleanup_error, "unreferenced texture asset cleanup failed");
    }

    tracing::debug!(
        profile_id = profile.id,
        profile_texture_id = texture.binding.id,
        texture_id = texture.texture.id,
        wardrobe_texture_id = wardrobe_texture.id,
        replaced_texture_id = previous.as_ref().map(|previous| previous.texture.id),
        "stored profile texture"
    );
    Ok(StoredTexture {
        texture,
        profile: profile.clone(),
        wardrobe_texture,
    })
}

/// Sanitizes and stores an uploaded texture as a wardrobe asset owned by
/// `user_id` without binding it to any profile, deduplicating by content
/// fingerprint when an identical asset already exists.
pub async fn store_wardrobe_texture<S>(
    state: &S,
    user_id: i64,
    texture_type: MinecraftTextureType,
    texture_model: MinecraftTextureModel,
    display_name: Option<&str>,
    source_path: PathBuf,
) -> std::result::Result<StoredWardrobeTexture, TextureError>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    user_services::ban::ensure_user_not_banned(state, user_id, capability::texture::UPLOAD)
        .await
        .map_err(TextureError::from)?;
    // Normalize BEFORE any IO (blob upload included) so an invalid name
    // fails fast with a validation error. The normalized value is passed
    // down; the store path no longer validates it, so the error never
    // travels through the TextureError::From mapping that would degrade it
    // into a 500 "Object storage failed".
    let display_name = match display_name {
        Some(name) => normalize_texture_display_name(name).map_err(|error| {
            TextureError::with_detail(TextureErrorKind::InvalidDisplayName, error.message())
        })?,
        None => None,
    };
    tracing::debug!(
        user_id,
        texture_type = ?texture_type,
        texture_model = ?texture_model,
        "storing wardrobe texture"
    );
    let texture = store_or_reuse_wardrobe_texture(
        state,
        StoreTextureAssetInput {
            user_id,
            texture_type,
            texture_model,
            source_path,
            display_name: display_name.as_deref(),
            cleanup_reason: "wardrobe texture insert failure",
        },
    )
    .await?;
    tracing::debug!(
        user_id,
        texture_id = texture.id,
        hash = %texture.hash,
        "stored wardrobe texture"
    );
    Ok(StoredWardrobeTexture { texture })
}

/// Migrates legacy texture rows that predate the wardrobe model: converts
/// still-bound rows into wardrobe assets, re-points duplicates onto the
/// surviving asset, and removes duplicate rows. Returns per-outcome counts.
// TODO(1.0): remove the pre-wardrobe binding conversion; remove when v0.1.0-beta.4 ships
// (the sweep ships in v0.1.0-beta.3, and a scheduled cleanup run on an upgraded instance
// converts that deployment's remaining pre-wardrobe rows).
pub async fn register_bound_textures_in_wardrobe<S>(
    state: &S,
) -> std::result::Result<WardrobeRegistrationResult, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let bindings = minecraft_profile_texture_repo::list_all(state.reader_db())
        .await
        .map_err(TextureError::from)?;
    let scanned_bindings =
        aster_forge_utils::numbers::usize_to_u64(bindings.len(), "wardrobe registration scan")
            .map_err(AsterError::from)
            .map_err(TextureError::from)?;
    let mut result = WardrobeRegistrationResult {
        scanned_bindings,
        converted_textures: 0,
        rebound_bindings: 0,
        removed_duplicate_textures: 0,
    };
    tracing::debug!(scanned_bindings, "registering bound textures in wardrobe");

    for binding in bindings {
        let Some(decision) = collect_bound_texture(state, &binding).await? else {
            continue;
        };
        match decision {
            BoundTextureCollection::Converted => {
                result.converted_textures = result.converted_textures.saturating_add(1);
                continue;
            }
            BoundTextureCollection::Rebound => {
                result.rebound_bindings = result.rebound_bindings.saturating_add(1);
            }
            BoundTextureCollection::SlotChanged => {}
        }

        // Only remove the duplicate asset once every profile binding moved
        // off it: the profile-texture FK cascades on asset deletion, so
        // deleting early would silently destroy a later binding from the
        // snapshot (and the scan would never see it again after an
        // interruption). Remaining bindings are handled by later iterations
        // or the next scan run.
        let remaining_bindings = minecraft_profile_texture_repo::count_by_texture_id(
            state.writer_db(),
            binding.texture.id,
        )
        .await
        .map_err(TextureError::from)?;
        if remaining_bindings != 0 {
            tracing::debug!(
                texture_id = binding.texture.id,
                remaining_bindings,
                "deferring duplicate texture removal until all bindings migrated"
            );
            continue;
        }
        // Re-checked on the locked row inside the deletion transaction: a
        // binding that committed after the outer count is spared (the
        // profile-texture FK would otherwise cascade-destroy it), and the
        // caller retries it on the next scan run.
        let duplicate_removed = deletion::delete_asset(
            state,
            binding.texture.id,
            deletion::AssetDeletionGuard::Unbound,
            "wardrobe registration duplicate texture",
        )
        .await?
        .is_some();
        if duplicate_removed {
            result.removed_duplicate_textures = result.removed_duplicate_textures.saturating_add(1);
        }
    }

    tracing::debug!(
        scanned_bindings = result.scanned_bindings,
        converted_textures = result.converted_textures,
        rebound_bindings = result.rebound_bindings,
        removed_duplicate_textures = result.removed_duplicate_textures,
        "finished registering bound textures in wardrobe"
    );
    Ok(result)
}

/// What the registration scan did with one bound asset.
#[derive(Debug)]
pub(in crate::services::texture) enum BoundTextureCollection {
    /// The asset itself entered its owner's wardrobe.
    Converted,
    /// The slot moved onto the wardrobe asset that already holds the
    /// fingerprint; the scanned asset is now a duplicate candidate.
    Rebound,
    /// Another asset holds the fingerprint, but the player changed the slot
    /// since the scan; the scanned asset may still be an orphan.
    SlotChanged,
}

/// Brings one bound asset into its owner's wardrobe, or re-points the slot at
/// the owner's existing wardrobe asset with the same fingerprint.
///
/// Runs under the owner lock like uploads and library copies, and decides
/// through the `(user_id, fingerprint)` unique constraint, so the scan order
/// and concurrent writers cannot produce two entries for one fingerprint.
/// Returns `None` when there is nothing to do (the asset is gone or a
/// concurrent writer already collected it).
///
/// Display names live only on wardrobe entries; a bound asset outside the
/// wardrobe has no name to inherit (every upload path creates its entry in
/// the same transaction, and `m20261129_000001` dropped the per-asset label
/// column), so a converted entry starts unnamed. An existing entry — the
/// rebind target, or one created concurrently — keeps its name untouched.
pub(in crate::services::texture) async fn collect_bound_texture<S>(
    state: &S,
    binding: &minecraft_profile_texture_repo::ProfileTexture,
) -> std::result::Result<Option<BoundTextureCollection>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let profile_id = binding.binding.profile_id;
    let texture_type = binding.binding.texture_type;
    let scanned_texture_id = binding.texture.id;
    let owner_id = binding.texture.user_id;
    let decision = with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async move |txn, effects| -> crate::errors::Result<Option<BoundTextureCollection>> {
            // The scanned owner was purged since the scan, with its assets: nothing to collect.
            if crate::db::repository::account_profile_repo::lock_by_id(txn, owner_id)
                .await?
                .is_none()
            {
                return Ok(None);
            }
            // The scan snapshot may be stale (model changed, asset deleted);
            // the fingerprint is derived from the locked row.
            let Some(texture) = minecraft_texture_repo::lock_by_id(txn, scanned_texture_id).await?
            else {
                return Ok(None);
            };
            // Binding changes lock the asset first, so this count is stable
            // until commit: an asset the player unbound since the scan is
            // left to unreferenced cleanup instead of entering the wardrobe.
            if minecraft_profile_texture_repo::count_by_texture_id(txn, texture.id).await? == 0 {
                return Ok(None);
            }
            match wardrobe_item_repo::collect_or_find_duplicate(txn, &texture, None, state.clock())
                .await?
            {
                wardrobe_item_repo::CollectOutcome::Collected { inserted: true, .. } => {
                    effects.invalidate_profile_textures(profile_id);
                    Ok(Some(BoundTextureCollection::Converted))
                }
                wardrobe_item_repo::CollectOutcome::Collected {
                    inserted: false, ..
                } => Ok(None),
                wardrobe_item_repo::CollectOutcome::Duplicate(existing) => {
                    // Only move the slot while it still points at the
                    // duplicate; a newer choice by the player is left alone.
                    if !minecraft_profile_texture_repo::rebind_if_current(
                        txn,
                        profile_id,
                        texture_type,
                        texture.id,
                        existing.texture_id,
                        state.clock().now(&texture)?,
                    )
                    .await?
                    {
                        return Ok(Some(BoundTextureCollection::SlotChanged));
                    }
                    effects.invalidate_profile_textures(profile_id);
                    effects.invalidate_texture_hash(&texture.hash);
                    Ok(Some(BoundTextureCollection::Rebound))
                }
            }
        },
    )
    .await
    .map_err(TextureError::from)?;
    if matches!(decision, Some(BoundTextureCollection::SlotChanged)) {
        tracing::debug!(
            profile_id,
            texture_id = scanned_texture_id,
            "skipping wardrobe registration rebind because the slot changed"
        );
    }
    Ok(decision)
}

struct StoreTextureAssetInput<'a> {
    user_id: i64,
    texture_type: MinecraftTextureType,
    texture_model: MinecraftTextureModel,
    source_path: PathBuf,
    display_name: Option<&'a str>,
    cleanup_reason: &'a str,
}

async fn store_or_reuse_wardrobe_texture<S>(
    state: &S,
    input: StoreTextureAssetInput<'_>,
) -> std::result::Result<minecraft_texture_repo::TextureAsset, TextureError>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + TextureStorageRuntimeState,
{
    let StoreTextureAssetInput {
        user_id,
        texture_type,
        texture_model,
        source_path,
        cleanup_reason,
        ..
    } = input;
    let policy = state.runtime_config().yggdrasil();
    let processed_path = temporary_processed_path(&source_path);
    tracing::debug!(
        user_id,
        texture_type = ?texture_type,
        texture_model = ?texture_model,
        max_texture_pixels = policy.max_texture_pixels,
        "processing texture asset"
    );
    // Every step that may create or read the processed temp file runs inside
    // this block so the single cleanup below covers all early returns
    // (sanitizer failure after creating the output, numeric conversion,
    // reservation failure) as well as the upload itself.
    let prepared = async {
        let processing = process_texture_file(
            &source_path,
            &processed_path,
            texture_type,
            policy.max_texture_pixels,
        )
        .await
        .map_err(|error| {
            TextureError::with_detail(TextureErrorKind::InvalidPng, error.message())
        })?;
        let file_size =
            aster_forge_utils::numbers::u64_to_i64(processing.file_size, "texture file size")
                .map_err(AsterError::from)
                .map_err(TextureError::from)?;
        let width = aster_forge_utils::numbers::u32_to_i32(processing.width, "texture width")
            .map_err(AsterError::from)
            .map_err(TextureError::from)?;
        let height = aster_forge_utils::numbers::u32_to_i32(processing.height, "texture height")
            .map_err(AsterError::from)
            .map_err(TextureError::from)?;
        let storage_key = object_storage_key(&processing.hash);
        // No lock: it stamps a new row no other transaction holds.
        let now = state
            .clock()
            .now_unlocked(WaitBound::NoLock)
            .map_err(AsterError::from)?;
        let reserved = crate::db::repository::texture_blob_repo::reserve_upload(
            state.writer_db(),
            crate::db::repository::texture_blob_repo::CreateTextureBlob {
                hash: &processing.hash,
                storage_key: &storage_key,
                mime_type: PNG_CONTENT_TYPE,
                file_size,
            },
            now,
        )
        .await
        .map_err(TextureError::from)?;
        let stored = state
            .texture_storage()
            .put_file(&storage_key, &processed_path)
            .await;
        Ok::<_, TextureError>((processing, width, height, reserved, stored))
    }
    .await;
    aster_forge_utils::fs::cleanup_temp_file(&processed_path).await;
    let (processing, width, height, reserved, stored) = prepared?;
    if let Err(error) = stored {
        cleanup_texture_blob_if_unreferenced(state, reserved.id, cleanup_reason).await;
        return Err(TextureError::from(error));
    }

    // Lock the owner before resolving the wardrobe fingerprint. Other owners
    // arbitrate physical deduplication with active_hash's unique constraint;
    // retry the whole transaction after that classified conflict (PostgreSQL
    // aborts a transaction on a constraint error).
    let mut outcome = Err(AsterError::internal_error("texture publication contention"));
    for attempt in 0_u64..8 {
        outcome = aster_forge_db::transaction::with_transaction(
            state.writer_db(),
            async |txn| -> crate::errors::Result<Option<minecraft_texture_repo::TextureAsset>> {
                // No profile row: the uploader's account was deleted and purged while the
                // upload ran. `None` is answered below with `InvalidToken`, as
                // `authenticate_texture_access` answers a token that is no longer live.
                let Some(owner) =
                    crate::db::repository::account_profile_repo::lock_by_id(txn, user_id).await?
                else {
                    return Ok(None);
                };
                let owner_group = owner.user_group_id;
                let now = state.clock().now(&owner)?;
                if let Some(existing) = minecraft_texture_repo::find_wardrobe_by_fingerprint(
                    txn,
                    user_id,
                    texture_type,
                    &processing.hash,
                    texture_model,
                )
                .await?
                {
                    let existing = minecraft_texture_repo::lock_by_id(txn, existing.id)
                        .await?
                        .map(Locked::into_row)
                        .ok_or_else(|| {
                            AsterError::record_not_found_code(
                                crate::api::error_code::AsterErrorCode::MinecraftTextureNotFound,
                                "reused texture disappeared",
                            )
                        })?;
                    if let Some(name) = input.display_name
                        && !wardrobe_item_repo::update_display_name(txn, existing.id, Some(name))
                            .await?
                    {
                        return Err(AsterError::record_not_found_code(
                            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                            "wardrobe entry disappeared",
                        ));
                    }
                    return Ok(Some(existing));
                }
                // Only a new texture row consumes quota; a content reuse above does not.
                user_services::group::ensure_texture_slot_in(txn, user_id, owner_group).await?;
                let blob = match crate::db::repository::texture_blob_repo::find_active_by_hash(
                    txn,
                    &processing.hash,
                )
                .await?
                {
                    Some(blob) => blob,
                    None => {
                        if !crate::db::repository::texture_blob_repo::activate_upload(
                            txn,
                            reserved.id,
                            &processing.hash,
                            now,
                        )
                        .await?
                        {
                            return Err(AsterError::validation_error_code(
                                crate::api::error_code::AsterErrorCode::MinecraftTextureUploadExpired,
                                "upload reservation expired",
                            ));
                        }
                        reserved.clone()
                    }
                };
                let texture = minecraft_texture_repo::create(
                    txn,
                    minecraft_texture_repo::CreateMinecraftTexture {
                        user_id,
                        texture_type,
                        blob_id: blob.id,
                        width,
                        height,
                        texture_model,
                    },
                    now,
                )
                .await?;
                wardrobe_item_repo::create(txn, &texture, input.display_name, now).await?;
                // A new upload of content that already carries unresolved
                // reports inherits them instead of starting clean (#114).
                inherit_pending_reports_for_content_on(
                    txn,
                    user_id,
                    &processing.hash,
                    texture.id,
                    None,
                    now,
                )
                .await?;
                Ok(Some(texture))
            },
        )
        .await;
        match &outcome {
            // An unknown commit outcome is not replay-safe: the transaction
            // may have committed, so it ends the loop like any other error.
            Err(error)
                if !error.database_commit_outcome_is_unknown()
                    && matches!(
                        error.database_error_kind(),
                        Some(
                            aster_forge_db::DatabaseErrorKind::UniqueConstraint
                                | aster_forge_db::DatabaseErrorKind::LockTimeout
                                | aster_forge_db::DatabaseErrorKind::Deadlock
                                | aster_forge_db::DatabaseErrorKind::SerializationFailure
                        )
                    ) =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(
                    5_u64.saturating_mul(attempt.saturating_add(1)),
                ))
                .await;
                continue;
            }
            _ => break,
        }
    }
    // Re-read/claim only this immutable generation, even after an ambiguous
    // commit. A committed asset holds a ref and therefore prevents cleanup.
    cleanup_texture_blob_if_unreferenced(state, reserved.id, cleanup_reason).await;
    outcome
        .map_err(TextureError::from)?
        .ok_or_else(|| TextureError::new(TextureErrorKind::InvalidToken))
}
