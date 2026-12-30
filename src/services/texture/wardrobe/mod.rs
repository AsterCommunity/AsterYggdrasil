//! Player wardrobe: metadata editing, listing, binding, and deletion.

pub use crate::db::repository::minecraft_texture_repo::WardrobeTextureListFilter;
/// Filter shape accepted by the wardrobe and public-library listings;
/// re-exported as part of this module's API so callers do not import the
/// repository directly.
use crate::services::texture::TEXTURE_TRANSACTIONS;
use crate::services::texture::asset::deletion;

use crate::db::repository::{
    minecraft_profile_texture_repo, minecraft_texture_repo, minecraft_texture_tag_repo,
    texture_library_round_repo, wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::commit_effects::CommitEffects;
use crate::services::texture::validation::{
    normalize_texture_display_name, normalize_texture_tag_ids,
};
use crate::services::user;
use aster_forge_api::{CursorPage, NullablePatch, PageLimit};
use aster_forge_db::transaction::with_transaction_effects;
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
};

use crate::services::texture::*;

/// Updates a wardrobe texture's display name or skin model on behalf of its
/// owner. `NullablePatch` fields distinguish "clear the value" from "leave
/// unchanged".
pub async fn update_wardrobe_texture_metadata<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
    display_name: NullablePatch<String>,
    texture_model: Option<MinecraftTextureModel>,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: CacheRuntimeState
        + crate::runtime::AccountRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    user::ban::ensure_user_not_banned(state, user_id, capability::texture::UPLOAD).await?;
    if texture_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
            "invalid wardrobe texture id",
        ));
    }
    let texture =
        minecraft_texture_repo::find_by_id_for_user(state.reader_db(), texture_id, user_id)
            .await?
            .ok_or_else(|| {
                AsterError::record_not_found_code(
                    crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                    format!("wardrobe texture '{texture_id}'"),
                )
            })?;
    if wardrobe_item_repo::find_by_texture(state.reader_db(), texture.id)
        .await?
        .is_none()
    {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
            format!("wardrobe texture '{texture_id}'"),
        ));
    }
    let display_name = match display_name {
        NullablePatch::Absent => None,
        NullablePatch::Null => Some(None),
        NullablePatch::Value(value) => Some(normalize_texture_display_name(&value)?),
    };
    let texture_model = texture_model.map(|model| {
        if texture.texture_type == MinecraftTextureType::Skin {
            model
        } else {
            MinecraftTextureModel::Default
        }
    });
    // The asset update and the wardrobe-label update commit together, so a
    // partial failure cannot leave a renamed asset without its label.
    let updated = with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async move |txn, effects| -> Result<Option<minecraft_texture_repo::TextureAsset>> {
            let updated = minecraft_texture_repo::update_wardrobe_metadata_for_user(
                txn,
                texture,
                user_id,
                minecraft_texture_repo::UpdateWardrobeTextureMetadata {
                    display_name: display_name.clone(),
                    texture_model,
                },
                state.clock(),
            )
            .await?;
            // `display_name` is `NullablePatch<String>`: a present patch
            // (value or null) updates or clears the wardrobe label; an
            // absent patch leaves it untouched. A missed update means the
            // entry vanished between the outer check and this transaction —
            // fail loudly instead of committing a renamed asset without its
            // label.
            if let Some(updated) = updated.as_ref()
                && let Some(display_name) = display_name.as_ref()
                && !wardrobe_item_repo::update_display_name(
                    txn,
                    updated.id,
                    display_name.as_deref(),
                )
                .await?
            {
                return Err(AsterError::record_not_found_code(
                    crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                    format!("wardrobe texture '{texture_id}'"),
                ));
            }
            // A requested model may differ from what the profile caches hold
            // even when it equals an earlier read (a concurrent update can
            // land in between), so every profile bound at commit time is
            // invalidated whenever a model was written.
            if updated.is_some() && texture_model.is_some() {
                for binding in
                    minecraft_profile_texture_repo::list_by_texture_id(txn, texture_id).await?
                {
                    effects.invalidate_profile_textures(binding.binding.profile_id);
                }
            }
            Ok(updated)
        },
    )
    .await
    .map_err(|error| {
        // Only a model change can collide: the owner already collects the
        // same content for the requested model.
        if error.database_error_kind() == Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint)
        {
            AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::WardrobeTextureDuplicate,
                "wardrobe already contains this texture with the requested model",
            )
        } else {
            error
        }
    })?
    .ok_or_else(|| {
        AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
            format!("wardrobe texture '{texture_id}'"),
        )
    })?;
    let tags = minecraft_texture_tag_repo::list_for_texture(state.reader_db(), updated.id).await?;
    let metadata =
        wardrobe_texture_metadata_with_tags_on(state.writer_db(), &updated, tags).await?;
    tracing::debug!(
        user_id,
        texture_id = updated.id,
        "wardrobe texture metadata updated"
    );
    Ok(metadata)
}

/// Replaces the full set of library tags on a wardrobe texture with the given
/// ids; duplicates are collapsed and every id must exist.
pub async fn replace_wardrobe_texture_tags<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
    tag_ids: &[i64],
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + crate::runtime::AccountRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    user::ban::ensure_user_not_banned(state, user_id, capability::texture::UPLOAD).await?;
    if texture_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
            "invalid wardrobe texture id",
        ));
    }
    let texture =
        minecraft_texture_repo::find_by_id_for_user(state.reader_db(), texture_id, user_id)
            .await?
            .ok_or_else(|| {
                AsterError::record_not_found_code(
                    crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                    format!("wardrobe texture '{texture_id}'"),
                )
            })?;
    if wardrobe_item_repo::find_by_texture(state.reader_db(), texture.id)
        .await?
        .is_none()
    {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
            format!("wardrobe texture '{texture_id}'"),
        ));
    }
    let unique_tag_ids = normalize_texture_tag_ids(tag_ids)?;
    let tags = minecraft_texture_tag_repo::find_by_ids(state.reader_db(), &unique_tag_ids).await?;
    if tags.len() != unique_tag_ids.len() {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
            "one or more texture library tags were not found",
        ));
    }
    // No lock: the texture's tag links are replaced without a lock on the texture.
    let now = state.clock().now_unlocked(TEXTURE_TRANSACTIONS)?;
    minecraft_texture_tag_repo::replace_texture_tags(
        state.writer_db(),
        texture.id,
        &unique_tag_ids,
        now,
    )
    .await?;
    // Post-write response: derived rows come from the writer.
    let metadata =
        wardrobe_texture_metadata_with_tags_on(state.writer_db(), &texture, tags).await?;
    tracing::debug!(
        user_id,
        texture_id = texture.id,
        tag_count = unique_tag_ids.len(),
        "wardrobe texture tags replaced"
    );
    Ok(metadata)
}

/// Cursor page over one user's wardrobe textures with tags included.
pub async fn list_wardrobe_textures_cursor<S>(
    state: &S,
    user_id: i64,
    limit: PageLimit,
    after: Option<minecraft_texture_repo::TextureListPosition>,
    filter: minecraft_texture_repo::WardrobeTextureListFilter,
) -> Result<CursorPage<MinecraftWardrobeTextureMetadata, TextureListCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    let slice = minecraft_texture_repo::list_by_user_cursor(
        state.reader_db(),
        user_id,
        limit,
        after,
        filter,
    )
    .await?;
    let next_cursor = slice.next_cursor.map(TextureListCursor::from);
    let textures = wardrobe_texture_metadata_by_texture_ids(state, &slice.items).await?;
    tracing::debug!(
        user_id,
        returned = textures.len(),
        total = slice.total,
        "wardrobe textures listed"
    );
    Ok(CursorPage::new(
        textures,
        slice.total,
        slice.limit,
        next_cursor,
    ))
}

/// Deletes one of the user's wardrobe textures (with blob cleanup when
/// unreferenced); fails after the ban check if the texture is not owned by
/// the user.
pub async fn delete_wardrobe_texture<S>(
    state: &S,
    user_id: i64,
    wardrobe_texture_id: i64,
) -> std::result::Result<minecraft_texture_repo::TextureAsset, TextureError>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    user::ban::ensure_user_not_banned(state, user_id, capability::texture::UPLOAD)
        .await
        .map_err(TextureError::from)?;
    tracing::debug!(
        user_id,
        texture_id = wardrobe_texture_id,
        "deleting wardrobe texture"
    );
    delete_wardrobe_texture_unchecked(state, user_id, wardrobe_texture_id).await
}

async fn delete_wardrobe_texture_unchecked<S>(
    state: &S,
    user_id: i64,
    wardrobe_texture_id: i64,
) -> std::result::Result<minecraft_texture_repo::TextureAsset, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let Some((deleted, _deleted_bindings)) = deletion::delete_asset(
        state,
        wardrobe_texture_id,
        deletion::AssetDeletionGuard::OwnedWardrobe(user_id),
        "wardrobe texture delete",
    )
    .await?
    else {
        return Err(TextureError::with_detail(
            TextureErrorKind::NotFound,
            format!("wardrobe texture #{wardrobe_texture_id}"),
        ));
    };

    tracing::debug!(
        user_id,
        texture_id = deleted.id,
        hash = %deleted.hash,
        "deleted wardrobe texture"
    );
    Ok(deleted)
}

/// Binds one of the user's wardrobe textures into a profile's `texture_type`
/// slot, replacing any previous binding. The texture's type must match the
/// slot, and caches are invalidated so launchers see the new texture.
/// Builds the wardrobe metadata for a just-completed write from the writer
/// handle.
pub async fn wardrobe_texture_metadata_from_writer<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    let tags = minecraft_texture_tag_repo::list_for_texture(state.writer_db(), texture.id).await?;
    wardrobe_texture_metadata_with_tags_on(state.writer_db(), texture, tags).await
}

/// Loads a wardrobe texture's display label for a response that just touched
/// the wardrobe entry.
pub async fn wardrobe_texture_display_name<S>(state: &S, texture_id: i64) -> Result<Option<String>>
where
    S: DatabaseRuntimeState,
{
    Ok(
        wardrobe_item_repo::find_by_texture(state.writer_db(), texture_id)
            .await?
            .and_then(|item| item.display_name),
    )
}

/// Equips an owned wardrobe asset in the selected profile slot.
pub async fn bind_wardrobe_texture_to_profile<S>(
    state: &S,
    user_id: i64,
    profile: &minecraft_profile::Model,
    wardrobe_texture_id: i64,
    texture_type: MinecraftTextureType,
) -> std::result::Result<StoredTexture, TextureError>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    user::ban::ensure_user_not_banned(state, user_id, capability::texture::UPLOAD)
        .await
        .map_err(TextureError::from)?;
    user::ban::ensure_user_not_banned(state, user_id, capability::profile::MANAGE)
        .await
        .map_err(TextureError::from)?;
    tracing::debug!(
        user_id,
        profile_id = profile.id,
        texture_id = wardrobe_texture_id,
        texture_type = ?texture_type,
        "binding wardrobe texture to profile"
    );
    let policy = state.runtime_config().yggdrasil();
    ensure_upload_allowed(&policy, texture_type)?;
    let Some(wardrobe_texture) = minecraft_texture_repo::find_by_id_for_user(
        state.reader_db(),
        wardrobe_texture_id,
        user_id,
    )
    .await
    .map_err(TextureError::from)?
    else {
        return Err(TextureError::with_detail(
            TextureErrorKind::NotFound,
            format!("wardrobe texture #{wardrobe_texture_id}"),
        ));
    };
    // Only collected assets are bindable, like every other wardrobe action;
    // retained historical rows outside the wardrobe are not offered.
    if !wardrobe_item_repo::exists_for_texture(state.reader_db(), wardrobe_texture.id)
        .await
        .map_err(TextureError::from)?
    {
        return Err(TextureError::with_detail(
            TextureErrorKind::NotFound,
            format!("wardrobe texture #{wardrobe_texture_id}"),
        ));
    }
    if wardrobe_texture.texture_type != texture_type {
        return Err(TextureError::with_detail(
            TextureErrorKind::InvalidTextureType,
            "Wardrobe texture type does not match the target slot.",
        ));
    }
    // The bind decision runs in one transaction under the texture row lock:
    // the target row is locked, then the withdrawn verdict is read, then the
    // slot is written. Every library-round write — submission, withdrawal,
    // review — holds the same texture lock, so a verdict can no longer flip
    // between an outside read and the write (review 2026-12-21 m7). The
    // refusal keeps its shape: a texture whose latest round is `Withdrawn`
    // lost its public grant to a moderation verdict or an explicit
    // departure, so new bindings stay refused until resubmission (the round
    // enum does not distinguish the two origins, and a deliberately unbound
    // self-withdrawn texture also needs resubmission before it can be
    // re-equipped); existing bindings keep wearing (the byte layer judges
    // per request), and hash-level revocation across copies stays the admin
    // hash-cleanup path.
    let (texture, previous) = aster_forge_db::transaction::with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn,
               effects|
               -> std::result::Result<
            (
                minecraft_profile_texture_repo::ProfileTexture,
                Option<minecraft_profile_texture_repo::ProfileTexture>,
            ),
            TextureError,
        > {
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
            .map_err(|error| {
                // The locked read above reports a vanished bind target, and a
                // deletion racing the write itself fails the binding's
                // foreign key; both mean the target is gone. Concurrent binds
                // of an empty slot cannot conflict (the upsert resolves the
                // slot's unique index itself), so every other failure stays
                // an internal error.
                let gone = matches!(error, AsterError::RecordNotFound(_))
                    || error.database_error_kind()
                        == Some(aster_forge_db::DatabaseErrorKind::ForeignKeyConstraint);
                if gone {
                    TextureError::with_detail(
                        TextureErrorKind::NotFound,
                        format!("wardrobe texture #{}", wardrobe_texture.id),
                    )
                } else {
                    TextureError::from(error)
                }
            })?;
            // Cache invalidation rides the commit boundary: it runs when the
            // commit is confirmed **and** when its outcome is unknown, so a
            // committed-but-unreported bind never leaves a stale textures
            // property behind.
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
    .await?;

    if let Some(previous) = previous.as_ref()
        && previous.texture.id != texture.texture.id
        && let Err(error) = deletion::delete_asset(
            state,
            previous.texture.id,
            deletion::AssetDeletionGuard::Unreferenced,
            "wardrobe bind",
        )
        .await
    {
        tracing::warn!(?error, "unreferenced texture asset cleanup failed");
    }

    tracing::debug!(
        user_id,
        profile_id = profile.id,
        profile_texture_id = texture.binding.id,
        texture_id = texture.texture.id,
        replaced_texture_id = previous.as_ref().map(|previous| previous.texture.id),
        "bound wardrobe texture to profile"
    );
    Ok(StoredTexture {
        texture,
        profile: profile.clone(),
        wardrobe_texture,
    })
}
