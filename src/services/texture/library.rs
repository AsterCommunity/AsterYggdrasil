//! Texture-library review, moderation flows, and admin texture lifecycle.

/// Filter shapes accepted by the admin library/report listings; re-exported
/// as part of this module's API so callers do not import the repository
/// directly.
pub use crate::db::repository::minecraft_texture_repo::AdminTextureLibraryListFilter;
pub use crate::db::repository::minecraft_texture_report_repo::AdminTextureReportListFilter;

use super::moderation::{
    admin_texture_report, normalize_texture_tag_color, normalize_texture_tag_name,
};
use super::moderation::{
    admin_wardrobe_texture, ensure_texture_library_enabled, normalize_admin_report_note,
    normalize_report_message, normalize_review_note_optional, normalize_review_note_required,
    pending_admin_texture_report, public_reportable_texture, replace_library_texture_tags_on,
    texture_report_info, texture_report_infos_by_reports,
};
use crate::db::repository::{
    minecraft_texture_repo, minecraft_texture_report_repo, minecraft_texture_tag_repo,
    texture_library_round_repo, user_profile_repo, user_repo, wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::user;
use aster_forge_api::{CursorPage, DateTimeIdCursor, SortOrderNameIdCursor};
use aster_yggdrasil_model::entities::minecraft_texture;
use aster_yggdrasil_model::entities::texture_library_round;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundOrigin;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureLibraryRoundStatus, yggdrasil::MinecraftTextureReportReason,
    yggdrasil::MinecraftTextureReportStatus, yggdrasil::MinecraftTextureVisibility,
};
use chrono::{DateTime, Utc};

use super::*;

/// Lists every texture-library tag in sort order.
pub async fn list_texture_library_tags<S: DatabaseRuntimeState>(
    state: &S,
) -> Result<Vec<MinecraftTextureTagInfo>> {
    let tags = minecraft_texture_tag_repo::list(state.reader_db()).await?;
    Ok(tags.into_iter().map(texture_tag_info).collect())
}

/// Lists texture-library tags as a cursor page ordered by sort order, name,
/// and id; `limit` is clamped to 1-100 and `keyword` filters by name.
pub async fn list_texture_library_tags_paginated<S: DatabaseRuntimeState>(
    state: &S,
    limit: u64,
    after: Option<(i32, String, i64)>,
    keyword: Option<String>,
) -> Result<CursorPage<MinecraftTextureTagInfo, SortOrderNameIdCursor>> {
    let limit = limit.clamp(1, 100);
    let page = minecraft_texture_tag_repo::list_cursor(
        state.reader_db(),
        limit,
        after,
        minecraft_texture_tag_repo::MinecraftTextureTagListFilter { keyword },
    )
    .await?;
    let next_cursor = if page.has_more {
        page.items.last().map(|tag| SortOrderNameIdCursor {
            sort_order: tag.sort_order,
            name: tag.name.clone(),
            id: tag.id,
        })
    } else {
        None
    };
    Ok(CursorPage::new(
        page.items.into_iter().map(texture_tag_info).collect(),
        page.total,
        limit,
        next_cursor,
    ))
}

/// Creates a texture-library tag; names are normalized (trimmed, 1-64 chars)
/// and must be unique ignoring case, colors must be `#RRGGBB`.
pub async fn create_texture_library_tag<S: DatabaseRuntimeState>(
    state: &S,
    name: &str,
    color: &str,
    sort_order: Option<i32>,
) -> Result<MinecraftTextureTagInfo> {
    let (name, normalized_name) = normalize_texture_tag_name(name)?;
    let color = normalize_texture_tag_color(color)?;
    if minecraft_texture_tag_repo::find_by_normalized_name(state.reader_db(), &normalized_name)
        .await?
        .is_some()
    {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNameTaken,
            "texture library tag name already exists",
        ));
    }
    let tag = minecraft_texture_tag_repo::create(
        state.writer_db(),
        minecraft_texture_tag_repo::CreateMinecraftTextureTag {
            name: &name,
            normalized_name: &normalized_name,
            color: &color,
            sort_order: sort_order.unwrap_or(0),
        },
    )
    .await?;
    Ok(texture_tag_info(tag))
}

/// Partially updates a texture-library tag; only the supplied fields change,
/// and name uniqueness is enforced ignoring case against other tags.
pub async fn update_texture_library_tag<S: DatabaseRuntimeState>(
    state: &S,
    tag_id: i64,
    name: Option<&str>,
    color: Option<&str>,
    sort_order: Option<i32>,
) -> Result<MinecraftTextureTagInfo> {
    let tag = minecraft_texture_tag_repo::find_by_id(state.reader_db(), tag_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
                format!("texture library tag '{tag_id}'"),
            )
        })?;
    let (name, normalized_name) = match name {
        Some(name) => {
            let (name, normalized_name) = normalize_texture_tag_name(name)?;
            if let Some(existing) = minecraft_texture_tag_repo::find_by_normalized_name(
                state.reader_db(),
                &normalized_name,
            )
            .await?
                && existing.id != tag.id
            {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureLibraryTagNameTaken,
                    "texture library tag name already exists",
                ));
            }
            (Some(name.to_owned()), Some(normalized_name))
        }
        None => (None, None),
    };
    let color = color.map(normalize_texture_tag_color).transpose()?;
    let tag = minecraft_texture_tag_repo::update(
        state.writer_db(),
        tag,
        minecraft_texture_tag_repo::UpdateMinecraftTextureTag {
            name,
            normalized_name,
            color,
            sort_order,
        },
    )
    .await?;
    Ok(texture_tag_info(tag))
}

/// Deletes a texture-library tag by id; fails with not-found when the tag
/// does not exist.
pub async fn delete_texture_library_tag<S: DatabaseRuntimeState>(
    state: &S,
    tag_id: i64,
) -> Result<()> {
    if !minecraft_texture_tag_repo::delete(state.writer_db(), tag_id).await? {
        return Err(AsterError::record_not_found_code(
            crate::api::error_code::AsterErrorCode::TextureLibraryTagNotFound,
            format!("texture library tag '{tag_id}'"),
        ));
    }
    Ok(())
}

/// Guards that the texture's library entry currently holds `expected`; the
/// explicit entry row replaced the old `library_status` column read.
/// Validates the entry holds `expected` and returns its `submitted_at` (the
/// stamp that identifies "this round" of submission, so admin review writes
/// only apply to the round that was actually inspected).
/// Verifies the entry is in `expected` state and returns its stored
/// `submitted_at` verbatim (`None` included: historical rows migrated from
/// the old columns can carry a NULL submission stamp, and a review must
/// Verifies — on a **locked** read inside the caller's review transaction —
/// that the round is in `expected` state and returns the round verbatim
/// (`submitted_at` included, `None` for historical NULL stamps: the
/// conditional UPDATE matches it exactly). Because the check and the
/// subsequent conditional review UPDATE run in the same transaction on the
/// same locked row, the round the admin decided on is the round that gets
/// written.
async fn require_round_status_locked<C: sea_orm::ConnectionTrait>(
    txn: &C,
    round_id: i64,
    expected: MinecraftTextureLibraryRoundStatus,
) -> Result<texture_library_round::Model> {
    use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus as EntryStatus;
    let round = texture_library_round_repo::find_by_id_locked(txn, round_id).await?;
    let Some(round) = round.filter(|round| round.status == expected) else {
        let code = match expected {
            EntryStatus::Published => {
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPublished
            }
            _ => crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending,
        };
        return Err(AsterError::validation_error_code(
            code,
            "texture library round is not in the expected state",
        ));
    };
    Ok(round)
}

/// Submits a user's public wardrobe texture to the public texture library.
/// Requires the library feature and a public-visibility texture; the entry
/// enters `PendingReview` when runtime policy requires review, otherwise it
/// is published immediately.
pub async fn submit_texture_library_review<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    user::ban::ensure_user_not_banned(state, user_id, capability::texture_library::INTERACT)
        .await?;

    let now = chrono::Utc::now();
    let policy = crate::config::texture_library::RuntimeTextureLibraryPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let entry_status = if policy.review_required {
        MinecraftTextureLibraryRoundStatus::PendingReview
    } else {
        MinecraftTextureLibraryRoundStatus::Published
    };
    let reviewed_at = if policy.review_required {
        None
    } else {
        Some(now)
    };
    // The eligibility checks (ownership, wardrobe membership, public
    // visibility) run on the **locked** asset row inside the submit
    // transaction: a concurrent switch to private (which deletes the
    // library entry) serializes on the same row instead of racing the
    // upsert, so a private texture can never regain a library entry. The
    // response rows (written entry, wardrobe label, tags) are all carried
    // out of the transaction — no post-commit query can turn the committed
    // submission into an error or a stale view.
    let (texture, entry, wardrobe, submit_tags) =
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            let texture = minecraft_texture_repo::lock_by_id(txn, texture_id)
                .await?
                .filter(|texture| texture.user_id == user_id)
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                        format!("wardrobe texture '{texture_id}'"),
                    )
                })?;
            let wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                        format!("wardrobe texture '{texture_id}'"),
                    )
                })?;
            if texture.visibility != MinecraftTextureVisibility::Public {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPublic,
                    "texture must be public before it can be submitted to the library",
                ));
            }
            // Round init: an already-published texture must be withdrawn
            // first; an in-flight pending round is closed and replaced —
            // rounds are immutable once superseded, so a round id always
            // identifies one exact submission a reviewer rendered (a stale
            // decision can never land on the newer round). Status and
            // reviewed_at land together, so a review-free submission can
            // never be left published with an empty review stamp.
            let entry = match texture_library_round_repo::find_active_by_texture(txn, texture.id)
                .await?
            {
                Some(active) if active.status == MinecraftTextureLibraryRoundStatus::Published => {
                    return Err(AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending,
                        "texture is already published; withdraw it before resubmitting",
                    ));
                }
                Some(active) => {
                    // Close the superseded pending round, then open the
                    // replacement under the next per-texture round number.
                    texture_library_round_repo::update_review(
                        txn,
                        active.id,
                        MinecraftTextureLibraryRoundStatus::Withdrawn,
                        active.status,
                        active.submitted_at,
                        now,
                        None,
                        None,
                    )
                    .await?;
                    texture_library_round_repo::create_round(
                        txn,
                        texture.id,
                        MinecraftTextureLibraryRoundOrigin::UserSubmission,
                        entry_status,
                        now,
                        reviewed_at,
                    )
                    .await?
                }
                None => {
                    texture_library_round_repo::create_round(
                        txn,
                        texture.id,
                        MinecraftTextureLibraryRoundOrigin::UserSubmission,
                        entry_status,
                        now,
                        reviewed_at,
                    )
                    .await?
                }
            };
            let tags = minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
            Ok((texture, entry, Some(wardrobe), tags))
        })
        .await?;
    wardrobe_texture_metadata_from_rows(
        state,
        &texture,
        wardrobe.as_ref(),
        Some(&entry),
        submit_tags,
    )
    .await
}

/// Pulls a submitted texture back out of the public library, resetting its
/// library status to private and clearing submission/review timestamps.
pub async fn withdraw_texture_library_submission<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    user::ban::ensure_user_not_banned(state, user_id, capability::texture_library::INTERACT)
        .await?;
    // Ownership, wardrobe membership, and the round withdrawal all run on
    // the locked asset row inside the transaction, and the response rows
    // (asset, withdrawn round, wardrobe label, tags) are carried out of it:
    // the response describes the texture exactly as it exists after this
    // transaction commits, and no post-commit query can turn the committed
    // withdrawal into an error or a stale view.
    let (texture, withdrawn_round, wardrobe, withdraw_tags) =
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            let texture = minecraft_texture_repo::lock_by_id(txn, texture_id)
                .await?
                .filter(|texture| texture.user_id == user_id)
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                        format!("wardrobe texture '{texture_id}'"),
                    )
                })?;
            let wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                        format!("wardrobe texture '{texture_id}'"),
                    )
                })?;
            // Withdrawing marks the active round `withdrawn` and keeps it
            // as history — the same semantics an admin unpublish uses. No
            // active round means the texture never joined (or already
            // left): surfaced as NotFound.
            let active = texture_library_round_repo::find_active_by_texture(txn, texture.id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                        format!("wardrobe texture '{texture_id}'"),
                    )
                })?;
            let withdrawn_round = texture_library_round_repo::update_review(
                txn,
                active.id,
                MinecraftTextureLibraryRoundStatus::Withdrawn,
                active.status,
                active.submitted_at,
                chrono::Utc::now(),
                None,
                None,
            )
            .await?
            .ok_or_else(|| {
                AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPublished,
                    "texture library round was withdrawn during handling",
                )
            })?;
            // The tail expression is a concrete `Result`, anchoring the
            // closure's inferred error type (same shape as AsterDrive).
            minecraft_texture_tag_repo::list_for_texture(txn, texture.id)
                .await
                .map(|tags| (texture, withdrawn_round, wardrobe, tags))
        })
        .await?;
    wardrobe_texture_metadata_from_rows(
        state,
        &texture,
        Some(&wardrobe),
        Some(&withdrawn_round),
        withdraw_tags,
    )
    .await
}

pub async fn list_admin_texture_library_textures_cursor<S>(
    state: &S,
    limit: u64,
    after: Option<(chrono::DateTime<chrono::Utc>, i64)>,
    filter: minecraft_texture_repo::AdminTextureLibraryListFilter,
) -> Result<CursorPage<PublicTextureLibraryTextureMetadata, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let limit = limit.clamp(1, 100);
    let slice = minecraft_texture_repo::list_admin_library_textures_cursor(
        state.reader_db(),
        limit,
        after,
        filter,
    )
    .await?;
    let next_cursor = texture_next_cursor(&slice.items, slice.has_more);
    let textures = admin_texture_library_metadata_by_texture_ids(state, &slice.items).await?;
    Ok(CursorPage::new(textures, slice.total, limit, next_cursor))
}

pub(super) fn texture_next_cursor(
    textures: &[minecraft_texture::Model],
    has_more: bool,
) -> Option<DateTimeIdCursor> {
    if !has_more {
        return None;
    }
    textures.last().map(|texture| DateTimeIdCursor {
        value: texture.updated_at,
        id: texture.id,
    })
}

/// Loads one wardrobe texture by id for admin review, with admin-audience
/// metadata.
pub async fn get_admin_texture_library_texture<S>(
    state: &S,
    texture_id: i64,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let texture = admin_wardrobe_texture(state, texture_id).await?;
    admin_texture_library_metadata(state, &texture).await
}

/// Approves a pending library review round, publishing it and optionally
/// (re)setting its tags; requires the round to be in `PendingReview`. The
/// request addresses the **round** the admin rendered, so a newer round can
/// never be approved by accident.
pub async fn approve_texture_library_texture<S>(
    state: &S,
    reviewer_user_id: i64,
    round_id: i64,
    review_note: Option<String>,
    tag_ids: Option<&[i64]>,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let reviewed_at = chrono::Utc::now();
    let note = normalize_review_note_optional(review_note)?;
    // The review decision, the tag replacement, and the listing-order touch
    // commit together: a failed tag write rolls the publication back instead
    // of leaving a published texture without its tags. The texture row is
    // locked first (the same order the submission path uses — no
    // lock-order deadlock), the round is then re-read under the lock and
    // its status verified, and all response rows are carried out of the
    // transaction so no post-commit query can flip the decision.
    let (
        texture,
        review_round,
        review_tags,
        review_wardrobe,
        review_uploader,
        review_uploader_profile,
    ) = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Resolve the round without a lock only to learn its texture; the
        // locked re-read below is what the decision is verified against.
        let round_ref = texture_library_round_repo::find_by_id(txn, round_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("library round #{round_id}")))?;
        let source_texture_id = round_ref.texture_id;
        let texture = minecraft_texture_repo::lock_by_id(txn, source_texture_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("texture #{source_texture_id}")))?;
        if texture.visibility != MinecraftTextureVisibility::Public {
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPublic,
                "texture must be public before it can be published",
            ));
        }
        let locked_round = require_round_status_locked(
            txn,
            round_id,
            MinecraftTextureLibraryRoundStatus::PendingReview,
        )
        .await?;
        let reviewed_round = texture_library_round_repo::update_review(
            txn,
            round_id,
            MinecraftTextureLibraryRoundStatus::Published,
            MinecraftTextureLibraryRoundStatus::PendingReview,
            locked_round.submitted_at,
            reviewed_at,
            Some(reviewer_user_id),
            note.as_deref(),
        )
        .await?;
        let reviewed_round = reviewed_round.ok_or_else(|| {
            AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending,
                "texture library round was withdrawn during review",
            )
        })?;
        if let Some(tag_ids) = tag_ids {
            replace_library_texture_tags_on(txn, texture.id, tag_ids).await?;
        }
        let review_tags = minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
        let review_wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id).await?;
        let review_uploader = user_repo::find_by_id(txn, texture.user_id).await?;
        // The tail expression is a concrete `Result`, anchoring the
        // closure's inferred error type (same shape as AsterDrive).
        user_profile_repo::find_by_user_id(txn, texture.user_id)
            .await
            .map(|profile| {
                (
                    texture,
                    reviewed_round,
                    review_tags,
                    review_wardrobe,
                    review_uploader,
                    profile,
                )
            })
    })
    .await?;
    admin_texture_library_metadata_from_rows(
        state,
        &texture,
        review_wardrobe.as_ref(),
        &review_round,
        review_tags,
        &review_uploader,
        review_uploader_profile.as_ref(),
    )
    .await
}

/// Rejects a pending library review round with a required review note; the
/// texture stays in the owner's wardrobe and the round is marked `Rejected`.
/// The request addresses the **round** the admin rendered.
pub async fn reject_texture_library_texture<S>(
    state: &S,
    reviewer_user_id: i64,
    round_id: i64,
    review_note: Option<String>,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_review_note_required(review_note)?;
    let reviewed_at = chrono::Utc::now();
    // Same shape as the approve path: texture row locked first, round
    // re-read and verified under the lock, decision conditional on the
    // exact round, all response rows carried out.
    let (
        texture,
        review_round,
        review_tags,
        review_wardrobe,
        review_uploader,
        review_uploader_profile,
    ) = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        let round_ref = texture_library_round_repo::find_by_id(txn, round_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("library round #{round_id}")))?;
        let source_texture_id = round_ref.texture_id;
        let texture = minecraft_texture_repo::lock_by_id(txn, source_texture_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("texture #{source_texture_id}")))?;
        let locked_round = require_round_status_locked(
            txn,
            round_id,
            MinecraftTextureLibraryRoundStatus::PendingReview,
        )
        .await?;
        let reviewed_round = texture_library_round_repo::update_review(
            txn,
            round_id,
            MinecraftTextureLibraryRoundStatus::Rejected,
            MinecraftTextureLibraryRoundStatus::PendingReview,
            locked_round.submitted_at,
            reviewed_at,
            Some(reviewer_user_id),
            Some(note.as_str()),
        )
        .await?;
        let reviewed_round = reviewed_round.ok_or_else(|| {
            AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending,
                "texture library round was withdrawn during review",
            )
        })?;
        let review_tags = minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
        let review_wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id).await?;
        let review_uploader = user_repo::find_by_id(txn, texture.user_id).await?;
        // The tail expression is a concrete `Result`, anchoring the
        // closure's inferred error type (same shape as AsterDrive).
        user_profile_repo::find_by_user_id(txn, texture.user_id)
            .await
            .map(|profile| {
                (
                    texture,
                    reviewed_round,
                    review_tags,
                    review_wardrobe,
                    review_uploader,
                    profile,
                )
            })
    })
    .await?;
    admin_texture_library_metadata_from_rows(
        state,
        &texture,
        review_wardrobe.as_ref(),
        &review_round,
        review_tags,
        &review_uploader,
        review_uploader_profile.as_ref(),
    )
    .await
}

/// Takes a published library entry down: resets it to private, records the
/// reviewer note, and auto-accepts the texture's pending reports as handled.
pub async fn unpublish_texture_library_texture<S>(
    state: &S,
    reviewer_user_id: i64,
    round_id: i64,
    review_note: Option<String>,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_review_note_optional(review_note)?;
    let now = chrono::Utc::now();
    // The takedown and the auto-acceptance of the texture's pending reports
    // commit together — and the report disposition only runs after the
    // conditional review update is confirmed to have landed, so a miss
    // fails the transaction (reports stay pending, texture stays
    // published). The asset row is locked first (shared lock order with the
    // submission path), the entry check is a locked read inside this
    // transaction, and the withdrawn entry + tags are carried out for the
    // response.
    let (
        texture,
        review_round,
        review_tags,
        review_wardrobe,
        review_uploader,
        review_uploader_profile,
    ) = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Resolve the round without a lock only to learn its texture; the
        // locked re-read below is what the decision is verified against.
        let round_ref = texture_library_round_repo::find_by_id(txn, round_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("library round #{round_id}")))?;
        let source_texture_id = round_ref.texture_id;
        let texture = minecraft_texture_repo::lock_by_id(txn, source_texture_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("texture #{source_texture_id}")))?;
        let locked_round = require_round_status_locked(
            txn,
            round_id,
            MinecraftTextureLibraryRoundStatus::Published,
        )
        .await?;
        let reviewed_round = texture_library_round_repo::update_review(
            txn,
            round_id,
            MinecraftTextureLibraryRoundStatus::Withdrawn,
            MinecraftTextureLibraryRoundStatus::Published,
            locked_round.submitted_at,
            now,
            Some(reviewer_user_id),
            note.as_deref(),
        )
        .await?;
        let reviewed_round = reviewed_round.ok_or_else(|| {
            AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPublished,
                "texture library round was withdrawn during review",
            )
        })?;
        minecraft_texture_report_repo::handle_pending_for_texture(
            txn,
            source_texture_id,
            minecraft_texture_report_repo::HandleTextureReport {
                status: MinecraftTextureReportStatus::Accepted,
                admin_note: note,
                handled_by_user_id: reviewer_user_id,
                handled_at: now,
            },
        )
        .await?;
        let review_tags = minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
        let review_wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id).await?;
        let review_uploader = user_repo::find_by_id(txn, texture.user_id).await?;
        // The tail expression is a concrete `Result`, anchoring the
        // closure's inferred error type (same shape as AsterDrive).
        user_profile_repo::find_by_user_id(txn, texture.user_id)
            .await
            .map(|profile| {
                (
                    texture,
                    reviewed_round,
                    review_tags,
                    review_wardrobe,
                    review_uploader,
                    profile,
                )
            })
    })
    .await?;
    admin_texture_library_metadata_from_rows(
        state,
        &texture,
        review_wardrobe.as_ref(),
        &review_round,
        review_tags,
        &review_uploader,
        review_uploader_profile.as_ref(),
    )
    .await
}

/// Hard-deletes a wardrobe texture from the admin library view along with all
/// of its profile bindings and, when unreferenced, its stored blob. Returns a
/// pre-deletion metadata snapshot.
pub async fn delete_texture_library_texture<S>(
    state: &S,
    texture_id: i64,
) -> std::result::Result<DeletedTextureLibraryTexture, TextureError>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + TextureStorageRuntimeState
        + RuntimeConfigRuntimeState,
{
    if texture_id <= 0 {
        return Err(TextureError::with_detail(
            TextureErrorKind::NotFound,
            format!("texture library texture #{texture_id}"),
        ));
    }
    tracing::debug!(texture_id, "deleting admin texture library texture");
    let texture = minecraft_texture_repo::find_by_id(state.reader_db(), texture_id)
        .await
        .map_err(TextureError::from)?
        .ok_or_else(|| {
            TextureError::with_detail(
                TextureErrorKind::NotFound,
                format!("texture library texture #{texture_id}"),
            )
        })?;
    let metadata = admin_texture_library_metadata(state, &texture)
        .await
        .map_err(TextureError::from)?;
    let Some((deleted_texture, deleted_bindings)) = deletion::delete_texture_asset_admin(
        state,
        texture_id,
        "admin texture library texture delete",
    )
    .await?
    else {
        return Err(TextureError::with_detail(
            TextureErrorKind::NotFound,
            format!("texture library texture #{texture_id}"),
        ));
    };
    tracing::debug!(
        texture_id = deleted_texture.id,
        hash = %deleted_texture.hash,
        deleted_profile_binding_count = deleted_bindings,
        "deleted admin texture library texture"
    );
    Ok(DeletedTextureLibraryTexture {
        texture: metadata,
        deleted_profile_binding_count: aster_forge_utils::numbers::usize_to_u64(
            deleted_bindings,
            "deleted profile texture binding count",
        )
        .map_err(AsterError::from)
        .map_err(TextureError::from)?,
    })
}

/// Files a report against a public library texture. Self-reports and a
/// second pending report for the same texture by the same reporter are
/// rejected.
pub async fn create_texture_library_report<S>(
    state: &S,
    reporter_user_id: i64,
    texture_id: i64,
    reason: MinecraftTextureReportReason,
    message: Option<String>,
) -> Result<TextureReportInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    user::ban::ensure_user_not_banned(
        state,
        reporter_user_id,
        capability::texture_library::INTERACT,
    )
    .await?;
    let texture = public_reportable_texture(state, texture_id).await?;
    if texture.user_id == reporter_user_id {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureReportSelfReportNotAllowed,
            "users cannot report their own texture library entries",
        ));
    }
    if minecraft_texture_report_repo::find_pending_for_reporter_and_texture(
        state.reader_db(),
        reporter_user_id,
        texture_id,
    )
    .await?
    .is_some()
    {
        return Err(AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureReportPendingExists,
            "a pending report already exists for this texture",
        ));
    }

    let message = normalize_report_message(message)?;
    let report = minecraft_texture_report_repo::create(
        state.writer_db(),
        minecraft_texture_report_repo::CreateTextureReport {
            texture_id,
            reporter_user_id,
            reason,
            message,
        },
    )
    .await?;
    texture_report_info(state, &report).await
}

/// Admin cursor listing over texture reports, filtered by the given filter
/// set; entries carry reporter, handler, and texture snapshots.
pub async fn list_admin_texture_library_reports_cursor<S>(
    state: &S,
    limit: u64,
    filter: minecraft_texture_report_repo::AdminTextureReportListFilter,
    cursor: Option<(DateTime<Utc>, i64)>,
) -> Result<CursorPage<TextureReportInfo, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let page = minecraft_texture_report_repo::list_cursor(state.reader_db(), limit, filter, cursor)
        .await?;
    let next_cursor = if page.has_more {
        page.items.last().map(|report| DateTimeIdCursor {
            value: report.created_at,
            id: report.id,
        })
    } else {
        None
    };
    let items = texture_report_infos_by_reports(state, &page.items).await?;
    Ok(CursorPage::new(
        items,
        page.total,
        limit.clamp(1, 100),
        next_cursor,
    ))
}

/// Loads a single texture report by id for the admin report view.
pub async fn get_admin_texture_library_report<S>(
    state: &S,
    report_id: i64,
) -> Result<TextureReportInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let report = admin_texture_report(state, report_id).await?;
    texture_report_info(state, &report).await
}

/// Upholds a pending report: unpublishes the reported texture (resetting it
/// to private with the admin note) and marks the report accepted.
pub async fn accept_texture_library_report<S>(
    state: &S,
    handler_user_id: i64,
    report_id: i64,
    admin_note: Option<String>,
) -> Result<TextureReportInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let report = pending_admin_texture_report(state, report_id).await?;
    let note = normalize_admin_report_note(admin_note)?;
    let now = chrono::Utc::now();
    // The takedown and the report disposition commit together. The asset
    // row is locked first (shared lock order with the submission path), and
    // the entry round is resolved by a locked read in the same transaction:
    // the conditional review update only lands on the round the handler
    // actually saw; when it matches nothing (the entry moved on or is
    // gone), the report is accepted only after a locked re-read confirms
    // the texture is no longer published — otherwise the whole transaction
    // rolls back and the report stays pending for a fresh decision.
    let report =
        aster_forge_db::transaction::with_transaction(
            state.writer_db(),
            async move |txn| -> Result<
                aster_yggdrasil_model::entities::minecraft_texture_report::Model,
            > {
                minecraft_texture_repo::lock_by_id(txn, report.texture_id).await?;
                let active =
                    texture_library_round_repo::find_active_by_texture(txn, report.texture_id)
                        .await?;
                let applied = match active.as_ref() {
                    Some(round)
                        if round.status == MinecraftTextureLibraryRoundStatus::Published =>
                    {
                        texture_library_round_repo::update_review(
                            txn,
                            round.id,
                            MinecraftTextureLibraryRoundStatus::Withdrawn,
                            MinecraftTextureLibraryRoundStatus::Published,
                            round.submitted_at,
                            now,
                            Some(handler_user_id),
                            note.as_deref(),
                        )
                        .await?
                    }
                    _ => None,
                };
                if applied.is_none() {
                    // Re-read inside the transaction — with a lock, so MySQL's
                    // REPEATABLE READ cannot serve the stale pre-update
                    // snapshot: a free-review resubmit committed since must
                    // be visible here.
                    let fresh =
                        texture_library_round_repo::find_active_by_texture(txn, report.texture_id)
                            .await?;
                    let still_published = fresh.is_some_and(|round| {
                        round.status == MinecraftTextureLibraryRoundStatus::Published
                    });
                    if still_published {
                        return Err(AsterError::validation_error(
                            "texture library round changed during handling; retry",
                        ));
                    }
                    // No active round: the texture left the public library,
                    // so accepting the report is still correct.
                }
                minecraft_texture_report_repo::handle(
                    txn,
                    report,
                    minecraft_texture_report_repo::HandleTextureReport {
                        status: MinecraftTextureReportStatus::Accepted,
                        admin_note: note,
                        handled_by_user_id: handler_user_id,
                        handled_at: now,
                    },
                )
                .await?
                .ok_or_else(|| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::TextureReportNotPending,
                        "texture report was resolved concurrently",
                    )
                })
            },
        )
        .await?;
    texture_report_info(state, &report).await
}
