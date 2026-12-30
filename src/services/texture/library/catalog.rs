//! Public texture library catalog: published listing, detail, and copying a
//! published texture into the caller's wardrobe.

use crate::db::repository::{
    minecraft_texture_repo, minecraft_texture_tag_repo, wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{DatabaseRuntimeState, RuntimeConfigRuntimeState};
use crate::services::texture::asset::metadata::{
    public_texture_library_metadata_for_published, wardrobe_texture_metadata_with_tags_on,
};
use crate::services::texture::validation::{
    ensure_texture_library_enabled, normalize_texture_display_name_patch,
};
use crate::services::texture::{
    MinecraftWardrobeTextureMetadata, PublicTextureLibraryTextureMetadata, TextureListCursor,
};
use crate::services::user;
use aster_forge_api::{CursorPage, NullablePatch, PageLimit};
use aster_forge_db::transaction::with_read_snapshot;
use aster_yggdrasil_model::types::permission::capability;

/// Cursor page over the published public texture library; requires the
/// library feature.
pub async fn list_public_texture_library_cursor<S>(
    state: &S,
    limit: PageLimit,
    after: Option<minecraft_texture_repo::TextureListPosition>,
    filter: minecraft_texture_repo::WardrobeTextureListFilter,
) -> Result<CursorPage<PublicTextureLibraryTextureMetadata, TextureListCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    // Selection and projection read one snapshot: the published round and
    // display name shown are those that passed the filter.
    with_read_snapshot(state.reader_db(), async |snapshot| -> Result<_> {
        let slice =
            minecraft_texture_repo::list_public_wardrobe_cursor(snapshot, limit, after, filter)
                .await?;
        let next_cursor = slice.next_cursor.map(TextureListCursor::from);
        let textures =
            public_texture_library_metadata_for_published(state, snapshot, &slice.items).await?;
        tracing::debug!(
            returned = textures.len(),
            total = slice.total,
            "public texture library listed"
        );
        Ok(CursorPage::new(
            textures,
            slice.total,
            slice.limit,
            next_cursor,
        ))
    })
    .await
}

/// Fetches a single published library texture with public metadata; only
/// textures whose library status is published are visible here.
pub async fn get_public_texture_library_texture<S>(
    state: &S,
    texture_id: i64,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    if texture_id <= 0 {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
            "invalid public texture id",
        ));
    }
    let not_found = || {
        AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
            format!("public texture '{texture_id}'"),
        )
    };
    let metadata = with_read_snapshot(state.reader_db(), async |snapshot| -> Result<_> {
        let texture = minecraft_texture_repo::find_public_wardrobe_by_id(snapshot, texture_id)
            .await?
            .ok_or_else(not_found)?;
        public_texture_library_metadata_for_published(
            state,
            snapshot,
            std::slice::from_ref(&texture),
        )
        .await
    })
    .await?;
    let metadata = metadata.into_iter().next().ok_or_else(|| {
        tracing::debug!(
            texture_id,
            reason = "not_found",
            "public texture library lookup rejected"
        );
        not_found()
    })?;
    tracing::debug!(texture_id, "public texture library texture read");
    Ok(metadata)
}

/// Copies a published library texture into the caller's wardrobe as a private
/// asset, reusing the caller's existing asset with the same content
/// fingerprint when one exists. Source tags are carried over.
pub async fn copy_public_texture_to_wardrobe<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
    display_name: NullablePatch<String>,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + crate::runtime::AccountRuntimeState
        + crate::runtime::MetricsRuntimeState,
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
        tracing::debug!(
            user_id,
            source_texture_id = texture_id,
            copied_texture_id = existing.id,
            outcome = "reused",
            "copied public texture to current user wardrobe"
        );
        return wardrobe_texture_metadata_with_tags_on(state.writer_db(), &existing, tags).await;
    }

    let source_wardrobe = wardrobe_item_repo::find_by_texture(state.reader_db(), source.id).await?;
    let display_name = match display_name {
        NullablePatch::Absent => source_wardrobe.and_then(|item| item.display_name.clone()),
        patch @ (NullablePatch::Null | NullablePatch::Value(_)) => {
            normalize_texture_display_name_patch(patch)?
        }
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
            // flipped the texture to private after the outer read,
            // and a private source must not yield a wardrobe copy that
            // shares its storage key. Copy from the locked model, not the
            // stale snapshot.
            // The caller's account was deleted and purged while the request ran: answer as the
            // session check answers an account without its profile row.
            let Some(owner) =
                crate::db::repository::account_profile_repo::lock_by_id(txn, user_id).await?
            else {
                return Err(AsterError::auth_token_invalid("the account has no profile"));
            };
            let owner_group = owner.user_group_id;
            // The published-round check below is the publicness gate; the
            // source must merely exist under its lock.
            let source = minecraft_texture_repo::lock_by_id(txn, source.id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                        format!("source texture #{texture_id}"),
                    )
                })?;
            let now = state.clock().now(&source)?;
            let source = source.into_row();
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
            crate::services::user::group::ensure_texture_slot_in(txn, user_id, owner_group).await?;
            let copied = minecraft_texture_repo::create(txn, minecraft_texture_repo::CreateMinecraftTexture {
                user_id, blob_id: source.blob_id, texture_type: source.texture_type,
                texture_model: source.texture_model, width: source.width, height: source.height,
            }, now)
            .await?;
            wardrobe_item_repo::create(txn, &copied, display_name.as_deref(), now).await?;
            let source_tags = minecraft_texture_tag_repo::list_for_texture(txn, source.id).await?;
            let tag_ids = source_tags.iter().map(|tag| tag.id).collect::<Vec<_>>();
            if !tag_ids.is_empty() {
                minecraft_texture_tag_repo::replace_texture_tags(txn, copied.id, &tag_ids, now).await?;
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
    wardrobe_texture_metadata_with_tags_on(state.writer_db(), &copied, source_tags).await
}
