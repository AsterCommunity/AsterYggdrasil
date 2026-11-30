//! Player wardrobe: metadata editing, listing, copy-in, binding, and deletion.

pub use crate::db::repository::minecraft_texture_repo::WardrobeTextureListFilter;
/// Filter shape accepted by the wardrobe and public-library listings;
/// re-exported as part of this module's API so callers do not import the
/// repository directly.
use crate::services::texture::asset::deletion;

use crate::db::repository::{
    minecraft_profile_texture_repo, minecraft_texture_repo, minecraft_texture_tag_repo,
    wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::texture::library::review::texture_next_cursor;
use crate::services::texture::shared::{
    invalidate_profile_texture_caches, invalidate_profile_texture_caches_for_bindings,
    invalidate_texture_asset_caches,
};
use crate::services::texture::validation::{
    ensure_texture_library_enabled, normalize_texture_display_name_patch, normalize_texture_tag_ids,
};
use crate::services::user;
use aster_forge_api::{CursorPage, DateTimeIdCursor, NullablePatch};
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
    yggdrasil::MinecraftTextureVisibility,
};

use crate::services::texture::*;

/// Updates a wardrobe texture's display name, skin model, or visibility on
/// behalf of its owner. `NullablePatch` fields distinguish "clear the value"
/// from "leave unchanged".
pub async fn update_wardrobe_texture_metadata<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
    display_name: Option<NullablePatch<String>>,
    texture_model: Option<MinecraftTextureModel>,
    visibility: Option<MinecraftTextureVisibility>,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: CacheRuntimeState + DatabaseRuntimeState + RuntimeConfigRuntimeState,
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
    let display_name = display_name
        .map(normalize_texture_display_name_patch)
        .transpose()?;
    let texture_model = texture_model.map(|model| {
        if texture.texture_type == MinecraftTextureType::Skin {
            model
        } else {
            MinecraftTextureModel::Default
        }
    });
    let texture_model_changed =
        texture_model.is_some_and(|texture_model| texture_model != texture.texture_model);
    // The asset update and the wardrobe-label update commit together: the
    // visibility switch to `Private` also removes the library entry inside
    // `update_wardrobe_metadata_for_user`, so a partial failure must not
    // leave a public texture without its moderation history.
    let updated = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async move |txn| -> Result<Option<minecraft_texture_repo::TextureAsset>> {
            let updated = minecraft_texture_repo::update_wardrobe_metadata_for_user(
                txn,
                texture,
                user_id,
                minecraft_texture_repo::UpdateWardrobeTextureMetadata {
                    display_name: display_name.clone(),
                    texture_model,
                    visibility,
                },
            )
            .await?;
            // `display_name` is `Option<NullablePatch<String>>`: a present
            // patch (value or null) updates or clears the wardrobe label; an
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
            Ok(updated)
        },
    )
    .await?
    .ok_or_else(|| {
        AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
            format!("wardrobe texture '{texture_id}'"),
        )
    })?;
    if texture_model_changed {
        let bindings =
            minecraft_profile_texture_repo::list_by_texture_id(state.reader_db(), texture_id)
                .await?;
        invalidate_profile_texture_caches_for_bindings(state, &bindings).await;
    }
    let tags = minecraft_texture_tag_repo::list_for_texture(state.reader_db(), updated.id).await?;
    // Post-write response: derived rows come from the writer so a lagging
    // replica cannot render the pre-write state.
    wardrobe_texture_metadata_with_tags_on(state, state.writer_db(), &updated, tags).await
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
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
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
    minecraft_texture_tag_repo::replace_texture_tags(
        state.writer_db(),
        texture.id,
        &unique_tag_ids,
    )
    .await?;
    // Post-write response: derived rows come from the writer.
    wardrobe_texture_metadata_with_tags_on(state, state.writer_db(), &texture, tags).await
}

/// Cursor page over one user's wardrobe textures with tags included;
/// `limit` is clamped to 1-100.
pub async fn list_wardrobe_textures_cursor<S>(
    state: &S,
    user_id: i64,
    limit: u64,
    after: Option<(chrono::DateTime<chrono::Utc>, i64)>,
    filter: minecraft_texture_repo::WardrobeTextureListFilter,
) -> Result<CursorPage<MinecraftWardrobeTextureMetadata, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let limit = limit.clamp(1, 100);
    let slice = minecraft_texture_repo::list_by_user_cursor(
        state.reader_db(),
        user_id,
        limit,
        after,
        filter,
    )
    .await?;
    let next_cursor = texture_next_cursor(&slice.items, slice.has_more);
    let textures = wardrobe_texture_metadata_by_texture_ids(state, &slice.items).await?;
    Ok(CursorPage::new(textures, slice.total, limit, next_cursor))
}

/// Cursor page over the published public texture library; requires the
/// library feature and clamps `limit` to 1-100.
pub async fn list_public_texture_library_cursor<S>(
    state: &S,
    limit: u64,
    after: Option<(chrono::DateTime<chrono::Utc>, i64)>,
    filter: minecraft_texture_repo::WardrobeTextureListFilter,
) -> Result<CursorPage<PublicTextureLibraryTextureMetadata, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let limit = limit.clamp(1, 100);
    let slice = minecraft_texture_repo::list_public_wardrobe_cursor(
        state.reader_db(),
        limit,
        after,
        filter,
    )
    .await?;
    let next_cursor = texture_next_cursor(&slice.items, slice.has_more);
    let textures = public_texture_library_metadata_by_texture_ids(state, &slice.items).await?;
    Ok(CursorPage::new(textures, slice.total, limit, next_cursor))
}

/// Fetches a single published library texture with public metadata; only
/// textures whose library status is published are visible here.
pub async fn get_public_texture_library_texture<S>(
    state: &S,
    texture_id: i64,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    if texture_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
            "invalid public texture id",
        ));
    }
    let texture = minecraft_texture_repo::find_public_wardrobe_by_id(state.reader_db(), texture_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                format!("public texture '{texture_id}'"),
            )
        })?;
    public_texture_library_metadata(state, &texture).await
}

/// Copies a published library texture into the caller's wardrobe as a private
/// asset, reusing the caller's existing asset with the same content
/// fingerprint when one exists. Source tags are carried over.
pub async fn copy_public_texture_to_wardrobe<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
    display_name: Option<NullablePatch<String>>,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    user::ban::ensure_user_not_banned(state, user_id, capability::texture_library::INTERACT)
        .await?;
    if texture_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
            "invalid public texture id",
        ));
    }
    let source = minecraft_texture_repo::find_public_wardrobe_by_id(state.reader_db(), texture_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                format!("public texture '{texture_id}'"),
            )
        })?;

    if let Some(existing) = minecraft_texture_repo::find_wardrobe_by_fingerprint(
        state.reader_db(),
        user_id,
        source.texture_type,
        &source.hash,
        source.texture_model,
    )
    .await?
    {
        let tags =
            minecraft_texture_tag_repo::list_for_texture(state.reader_db(), existing.id).await?;
        // The reuse branch may have just backfilled the wardrobe entry on
        // the writer; the response derives from the writer so it reflects
        // that.
        return wardrobe_texture_metadata_with_tags_on(state, state.writer_db(), &existing, tags)
            .await;
    }

    let source_wardrobe = wardrobe_item_repo::find_by_texture(state.reader_db(), source.id).await?;
    let display_name = match display_name {
        Some(value) => normalize_texture_display_name_patch(value)?,
        None => source_wardrobe.and_then(|item| item.display_name.clone()),
    };
    if let Some(display_name) = display_name.as_deref()
        && minecraft_texture_repo::find_wardrobe_by_display_name(
            state.reader_db(),
            user_id,
            display_name,
        )
        .await?
        .is_some()
    {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::WardrobeTextureNameTaken,
            "wardrobe texture name already exists",
        ));
    }

    // The copied asset, its wardrobe membership, and the inherited tags
    // commit together: a partial failure must not leave an unreferenced
    // private asset that a later fingerprint lookup cannot re-adopt. The
    // source row is locked inside the transaction: a concurrent deletion of
    // the source (which may drop the blob when it was the last reference)
    // then serializes after this copy commits, and the reference count
    // still sees the copy — the blob survives for both.
    let (copied, source_tags) =
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            // The locked row is the source of truth: the owner may have
            // flipped the texture to private after the outer replica read,
            // and a private source must not yield a wardrobe copy that
            // shares its storage key. Copy from the locked model, not the
            // stale snapshot.
            crate::db::repository::user_repo::lock_by_id(txn, user_id).await?;
            let source = minecraft_texture_repo::lock_by_id(txn, source.id)
                .await?
                .filter(|locked| locked.visibility == MinecraftTextureVisibility::Public)
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                        format!("source texture #{texture_id}"),
                    )
                })?;
            let published = crate::db::repository::texture_library_round_repo::find_active_by_texture(txn, source.id).await?
                .is_some_and(|round| round.status == aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus::Published);
            if !published || !wardrobe_item_repo::exists_for_texture(txn, source.id).await? {
                return Err(AsterError::record_not_found_code(
                    crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                    "source texture is no longer published",
                ));
            }
            if let Some(existing) = minecraft_texture_repo::find_wardrobe_by_fingerprint(txn, user_id, source.texture_type, &source.hash, source.texture_model).await? {
                let tags = minecraft_texture_tag_repo::list_for_texture(txn, existing.id).await?;
                return Ok((existing, tags));
            }
            let copied = minecraft_texture_repo::create(txn, minecraft_texture_repo::CreateMinecraftTexture {
                user_id, blob_id: source.blob_id, texture_type: source.texture_type,
                texture_model: source.texture_model, width: source.width, height: source.height,
                visibility: MinecraftTextureVisibility::Private,
            })
            .await?;
            wardrobe_item_repo::create(txn, user_id, copied.id, display_name.as_deref()).await?;
            let source_tags = minecraft_texture_tag_repo::list_for_texture(txn, source.id).await?;
            let tag_ids = source_tags.iter().map(|tag| tag.id).collect::<Vec<_>>();
            if !tag_ids.is_empty() {
                minecraft_texture_tag_repo::replace_texture_tags(txn, copied.id, &tag_ids).await?;
            }
            // The typed binding anchors the closure's inferred error type
            // without a bare `Ok(...)` tail (same shape as AsterDrive).
            let copied_pair: Result<(minecraft_texture_repo::TextureAsset, _)> = Ok((copied, source_tags));
            copied_pair
        })
        .await?;
    tracing::debug!(
        user_id,
        source_texture_id = source.id,
        copied_texture_id = copied.id,
        "copied public texture to current user wardrobe"
    );
    // Post-write response: derived rows come from the writer.
    wardrobe_texture_metadata_with_tags_on(state, state.writer_db(), &copied, source_tags).await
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
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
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

/// Deletes every wardrobe texture owned by the user, skipping textures that
/// vanish concurrently; returns the rows that were removed.
pub async fn delete_all_wardrobe_textures_for_user<S>(
    state: &S,
    user_id: i64,
) -> std::result::Result<Vec<minecraft_texture_repo::TextureAsset>, TextureError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let textures = minecraft_texture_repo::list_by_user(state.reader_db(), user_id)
        .await
        .map_err(TextureError::from)?;
    let mut deleted = Vec::with_capacity(textures.len());
    for texture in textures {
        let texture_id = texture.id;
        match delete_wardrobe_texture_unchecked(state, user_id, texture_id).await {
            Ok(texture) => deleted.push(texture),
            Err(error) if error.kind() == TextureErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(deleted)
}

/// Binds one of the user's wardrobe textures into a profile's `texture_type`
/// slot, replacing any previous binding. The texture's type must match the
/// slot, and caches are invalidated so launchers see the new texture.
/// Builds the wardrobe metadata for a just-completed write: tags and the
/// derived rows are read from the **writer** so the upload response reflects
/// this upload even on a lagging replica.
pub async fn wardrobe_texture_metadata_from_writer<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let tags = minecraft_texture_tag_repo::list_for_texture(state.writer_db(), texture.id).await?;
    wardrobe_texture_metadata_with_tags_on(state, state.writer_db(), texture, tags).await
}

/// Loads a wardrobe texture's display label on the **writer** — this is a
/// read-after-write for responses that just touched the wardrobe entry, so
/// a lagging replica must not be consulted.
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
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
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
    ensure_upload_allowed(profile, texture_type)?;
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
            "wardrobe texture #{wardrobe_texture_id}",
        ));
    };
    if wardrobe_texture.texture_type != texture_type {
        return Err(TextureError::with_detail(
            TextureErrorKind::InvalidTextureType,
            "Wardrobe texture type does not match the target slot.",
        ));
    }

    let previous = minecraft_profile_texture_repo::find_by_profile_and_type(
        state.reader_db(),
        profile.id,
        texture_type,
    )
    .await
    .map_err(TextureError::from)?;
    let texture = minecraft_profile_texture_repo::upsert_for_profile(
        state.writer_db(),
        minecraft_profile_texture_repo::UpsertMinecraftProfileTexture {
            profile_id: profile.id,
            texture_id: wardrobe_texture.id,
            texture_type,
        },
    )
    .await
    .map_err(|error| {
        // A texture deleted between the replica existence read and this
        // write fails the FK; surface it as the NotFound the bind semantics
        // imply instead of a raw database error.
        let message = error.to_string();
        if message.contains("constraint failed")
            || message.contains("FOREIGN KEY")
            || message.contains("foreign key")
            || message.contains("Duplicate entry")
        {
            TextureError::with_detail(
                TextureErrorKind::NotFound,
                format!("wardrobe texture #{}", wardrobe_texture.id),
            )
        } else {
            TextureError::from(error)
        }
    })?;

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
    invalidate_profile_texture_caches(state, profile.id).await;
    invalidate_texture_asset_caches(state, &texture.texture).await;
    if let Some(previous) = previous.as_ref() {
        invalidate_texture_asset_caches(state, &previous.texture).await;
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
