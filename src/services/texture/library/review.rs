//! Texture submission and round-addressed moderation.

use crate::db::repository::{
    minecraft_profile_texture_repo, minecraft_texture_repo, minecraft_texture_report_repo,
    minecraft_texture_tag_repo, texture_library_round_repo, wardrobe_item_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    AccountRuntimeState, CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState,
    TextureStorageRuntimeState,
};
use crate::services::texture::asset::deletion;
use crate::services::texture::validation::{
    admin_wardrobe_texture, ensure_texture_library_enabled, normalize_review_note_optional,
    normalize_review_note_required, replace_library_texture_tags_on, require_report_transition,
};
use crate::services::user;
use crate::services::user::account::AccountUser;
use aster_forge_api::{CursorPage, PageLimit};
use aster_forge_db::lock::Locked;
use aster_yggdrasil_model::entities::texture_library_round;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundOrigin;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureLibraryRoundStatus, yggdrasil::MinecraftTextureReportStatus,
};

use crate::services::texture::*;

/// Re-reads the exact addressed round under lock and validates its expected
/// status before the conditional review write in the same transaction.
async fn require_round_status_locked<C: aster_forge_db::transaction::InTransaction>(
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
            EntryStatus::PendingReview | EntryStatus::Rejected | EntryStatus::Withdrawn => {
                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending
            }
        };
        return Err(AsterError::validation_error_code(
            code,
            "texture library round is not in the expected state",
        ));
    };
    Ok(round.into_row())
}

/// Submits a user's public wardrobe texture to the public texture library.
/// Requires the library feature and a collected (wardrobe) texture; the entry
/// enters `PendingReview` when runtime policy requires review, otherwise it
/// is published immediately.
pub async fn submit_texture_library_review<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + AccountRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    user::ban::ensure_user_not_banned(state, user_id, capability::texture_library::INTERACT)
        .await?;

    let policy = state.runtime_config().texture_library();
    let entry_status = if policy.review_required {
        MinecraftTextureLibraryRoundStatus::PendingReview
    } else {
        MinecraftTextureLibraryRoundStatus::Published
    };
    // The eligibility checks (ownership, wardrobe membership) run on the
    // **locked** asset row inside the submit transaction, serializing with
    // concurrent wardrobe writes instead of racing the upsert. The response
    // rows (written entry, wardrobe label, tags) are all carried out of the
    // transaction — no post-commit query can turn the committed submission
    // into an error or a stale view.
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
            let now = state.clock().now(&texture)?;
            let texture = texture.into_row();
            let reviewed_at = if policy.review_required {
                None
            } else {
                Some(now)
            };
            let wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::WardrobeTextureNotFound,
                        format!("wardrobe texture '{texture_id}'"),
                    )
                })?;
            // Round init: an already-published texture must be withdrawn
            // first; an in-flight pending round is closed and replaced —
            // rounds are immutable once superseded, so a round id always
            // identifies one exact submission a reviewer rendered (a stale
            // decision can never land on the newer round). Status and
            // reviewed_at land together, so a review-free submission can
            // never be left published with an empty review stamp.
            let entry = match texture_library_round_repo::find_active_by_texture(txn, texture.id)
                .await?
                .map(Locked::into_row)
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
            // Resubmitting content that already carries unresolved reports
            // makes the new round inherit them instead of starting clean (#114).
            inherit_pending_reports_for_content_on(
                txn,
                user_id,
                &texture.hash,
                texture.id,
                Some(entry.id),
                now,
            )
            .await?;
            let tags = minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
            Ok((texture, entry, Some(wardrobe), tags))
        })
        .await?;
    let metadata =
        wardrobe_texture_metadata_from_rows(&texture, wardrobe.as_ref(), Some(&entry), submit_tags)
            .await?;
    tracing::debug!(
        user_id,
        texture_id = texture.id,
        round_id = entry.id,
        status = entry.status.as_str(),
        "texture library submission completed"
    );
    Ok(metadata)
}

/// Pulls a submitted texture back out of the public library, resetting its
/// library status to private and clearing submission/review timestamps.
pub async fn withdraw_texture_library_submission<S>(
    state: &S,
    user_id: i64,
    texture_id: i64,
) -> Result<MinecraftWardrobeTextureMetadata>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + AccountRuntimeState
        + crate::runtime::MetricsRuntimeState,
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
            let now = state.clock().now(&texture)?;
            let texture = texture.into_row();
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
                .map(Locked::into_row)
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
                now,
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
    let metadata = wardrobe_texture_metadata_from_rows(
        &texture,
        Some(&wardrobe),
        Some(&withdrawn_round),
        withdraw_tags,
    )
    .await?;
    tracing::debug!(
        user_id,
        texture_id = texture.id,
        round_id = withdrawn_round.id,
        "texture library submission withdrawn"
    );
    Ok(metadata)
}

/// Lists collected textures with library review metadata using a keyset cursor.
pub async fn list_admin_texture_library_textures_cursor<S>(
    state: &S,
    limit: PageLimit,
    after: Option<minecraft_texture_repo::TextureListPosition>,
    filter: minecraft_texture_repo::AdminTextureLibraryListFilter,
) -> Result<CursorPage<PublicTextureLibraryTextureMetadata, TextureListCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    let slice = minecraft_texture_repo::list_admin_library_textures_cursor(
        state.reader_db(),
        limit,
        after,
        filter,
    )
    .await?;
    let next_cursor = slice.next_cursor.map(TextureListCursor::from);
    let textures = admin_texture_library_metadata_by_texture_ids(state, &slice.items).await?;
    Ok(CursorPage::new(
        textures,
        slice.total,
        slice.limit,
        next_cursor,
    ))
}

/// Loads one wardrobe texture by id for admin review, with admin-audience
/// metadata.
pub async fn get_admin_texture_library_texture<S>(
    state: &S,
    texture_id: i64,
) -> Result<PublicTextureLibraryTextureMetadata>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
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
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_review_note_optional(review_note)?;
    // The review decision, the tag replacement, and the listing-order touch
    // commit together: a failed tag write rolls the publication back instead
    // of leaving a published texture without its tags. The texture row is
    // locked first (the same order the submission path uses — no
    // lock-order deadlock), the round is then re-read under the lock and
    // its status verified, and all response rows are carried out of the
    // transaction so no post-commit query can flip the decision.
    let accounts = state.accounts().accounts();
    let (texture, review_round, review_tags, review_wardrobe, review_uploader) =
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            // Resolve the round without a lock only to learn its texture; the
            // locked re-read below is what the decision is verified against.
            let round_ref = texture_library_round_repo::find_by_id(txn, round_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryRoundNotFound,
                        format!("library round #{round_id}"),
                    )
                })?;
            let source_texture_id = round_ref.texture_id;
            let texture = minecraft_texture_repo::lock_by_id(txn, source_texture_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                        format!("texture #{source_texture_id}"),
                    )
                })?;
            let reviewed_at = state.clock().now(&texture)?;
            let texture = texture.into_row();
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
                replace_library_texture_tags_on(txn, texture.id, tag_ids, reviewed_at).await?;
            }
            let review_tags = minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
            let review_wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id).await?;
            // The tail expression is a concrete `Result`, anchoring the
            // closure's inferred error type (same shape as AsterDrive).
            uploader_on(txn, accounts, texture.user_id)
                .await
                .map(|review_uploader| {
                    (
                        texture,
                        reviewed_round,
                        review_tags,
                        review_wardrobe,
                        review_uploader,
                    )
                })
        })
        .await?;
    let metadata = admin_texture_library_metadata_from_rows(
        state,
        &texture,
        review_wardrobe.as_ref(),
        &review_round,
        review_tags,
        &review_uploader,
    )
    .await?;
    tracing::debug!(
        reviewer_user_id,
        round_id,
        texture_id = texture.id,
        outcome = "approved",
        "texture library review completed"
    );
    Ok(metadata)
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
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_review_note_required(review_note)?;
    // Same shape as the approve path: texture row locked first, round
    // re-read and verified under the lock, decision conditional on the
    // exact round, all response rows carried out.
    let accounts = state.accounts().accounts();
    let (texture, review_round, review_tags, review_wardrobe, review_uploader) =
        aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
            let round_ref = texture_library_round_repo::find_by_id(txn, round_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryRoundNotFound,
                        format!("library round #{round_id}"),
                    )
                })?;
            let source_texture_id = round_ref.texture_id;
            let texture = minecraft_texture_repo::lock_by_id(txn, source_texture_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                        format!("texture #{source_texture_id}"),
                    )
                })?;
            let reviewed_at = state.clock().now(&texture)?;
            let texture = texture.into_row();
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
            // The tail expression is a concrete `Result`, anchoring the
            // closure's inferred error type (same shape as AsterDrive).
            uploader_on(txn, accounts, texture.user_id)
                .await
                .map(|review_uploader| {
                    (
                        texture,
                        reviewed_round,
                        review_tags,
                        review_wardrobe,
                        review_uploader,
                    )
                })
        })
        .await?;
    let metadata = admin_texture_library_metadata_from_rows(
        state,
        &texture,
        review_wardrobe.as_ref(),
        &review_round,
        review_tags,
        &review_uploader,
    )
    .await?;
    tracing::debug!(
        reviewer_user_id,
        round_id,
        texture_id = texture.id,
        outcome = "rejected",
        "texture library review completed"
    );
    Ok(metadata)
}

/// Takes a published library entry down: resets it to private, records the
/// reviewer note, auto-accepts the texture's pending reports as handled, and
/// releases every profile binding of the texture in the same transaction —
/// violating content must not stay wearable after the takedown (a user's own
/// withdrawal keeps wearing intact; this is the admin-side loop closer).
pub async fn unpublish_texture_library_texture<S>(
    state: &S,
    reviewer_user_id: i64,
    round_id: i64,
    review_note: Option<String>,
) -> Result<UnpublishedTextureLibraryTexture>
where
    S: CacheRuntimeState
        + crate::runtime::AccountRuntimeState
        + DatabaseRuntimeState
        + TextureStorageRuntimeState
        + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_review_note_optional(review_note)?;
    // The takedown and the auto-acceptance of the texture's pending reports
    // commit together — and the report disposition only runs after the
    // conditional review update is confirmed to have landed, so a miss
    // fails the transaction (reports stay pending, texture stays
    // published). The asset row is locked first (shared lock order with the
    // submission path), the entry check is a locked read inside this
    // transaction, and the withdrawn entry + tags are carried out for the
    // response.
    let accounts = state.accounts().accounts();
    let (texture, review_round, review_tags, review_wardrobe, review_uploader, released_bindings) =
        aster_forge_db::transaction::with_transaction_effects(
            state.writer_db(),
            crate::services::commit_effects::CommitEffects::new(state),
            async |txn, effects| -> Result<_> {
                // Resolve the round without a lock only to learn its texture; the
                // locked re-read below is what the decision is verified against.
                let round_ref = texture_library_round_repo::find_by_id(txn, round_id)
                    .await?
                    .ok_or_else(|| {
                        AsterError::record_not_found_code(
                            crate::api::error_code::AsterErrorCode::TextureLibraryRoundNotFound,
                            format!("library round #{round_id}"),
                        )
                    })?;
                let source_texture_id = round_ref.texture_id;
                let texture = minecraft_texture_repo::lock_by_id(txn, source_texture_id)
                    .await?
                    .ok_or_else(|| {
                        AsterError::record_not_found_code(
                            crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotFound,
                            format!("texture #{source_texture_id}"),
                        )
                    })?;
                let now = state.clock().now(&texture)?;
                let texture = texture.into_row();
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
                // Only the reports targeting this publication are decided here:
                // pending reports from superseded rounds were inherited by the
                // resubmission's new round, so they target it too.
                let accepted_status = require_report_transition(
                    MinecraftTextureReportStatus::Pending,
                    ReportEvent::Accept,
                )?
                .state
                .status()
                .ok_or_else(|| AsterError::internal_error("accepted report has no status"))?;
                minecraft_texture_report_repo::handle_pending_for_round(
                    txn,
                    round_id,
                    minecraft_texture_report_repo::HandleTextureReport {
                        status: accepted_status,
                        admin_note: note,
                        handled_by_user_id: reviewer_user_id,
                        handled_at: now,
                    },
                )
                .await?;
                // The takedown withdraws the texture's only active round, so the
                // content loses its serving grant: release every profile binding
                // under the held asset lock, and evict the affected profiles'
                // cached textures properties so launchers stop seeing the
                // withdrawn URL.
                let released_bindings =
                    minecraft_profile_texture_repo::delete_by_texture_id(txn, texture.id).await?;
                for binding in &released_bindings {
                    effects.invalidate_profile_textures(binding.binding.profile_id);
                }
                let review_tags =
                    minecraft_texture_tag_repo::list_for_texture(txn, texture.id).await?;
                let review_wardrobe = wardrobe_item_repo::find_by_texture(txn, texture.id).await?;
                // The tail expression is a concrete `Result`, anchoring the
                // closure's inferred error type (same shape as AsterDrive).
                uploader_on(txn, accounts, texture.user_id)
                    .await
                    .map(|review_uploader| {
                        (
                            texture,
                            reviewed_round,
                            review_tags,
                            review_wardrobe,
                            review_uploader,
                            released_bindings,
                        )
                    })
            },
        )
        .await?;
    let texture = admin_texture_library_metadata_from_rows(
        state,
        &texture,
        review_wardrobe.as_ref(),
        &review_round,
        review_tags,
        &review_uploader,
    )
    .await?;
    let released_profile_binding_count = aster_forge_utils::numbers::usize_to_u64(
        released_bindings.len(),
        "released profile texture binding count",
    )?;
    tracing::debug!(
        reviewer_user_id,
        round_id,
        texture_id = texture.id,
        released_profile_binding_count,
        "texture library entry unpublished"
    );
    Ok(UnpublishedTextureLibraryTexture {
        released_profile_binding_count,
        texture,
    })
}

/// Hard-deletes a wardrobe texture from the admin library view along with all
/// of its profile bindings and, when unreferenced, its stored blob. Returns a
/// pre-deletion metadata snapshot. `staff` must be allowed to manage the texture's owner, judged
/// in the deletion's transaction.
pub async fn delete_texture_library_texture<S>(
    state: &S,
    staff: aster_forge_auth::AccountId,
    texture_id: i64,
) -> std::result::Result<DeletedTextureLibraryTexture, TextureError>
where
    S: CacheRuntimeState
        + crate::runtime::AccountRuntimeState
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
    // The owner never changes: the profile rows are locked before the asset's.
    let deleted = aster_forge_db::transaction::with_transaction_effects(
        state.writer_db(),
        crate::services::commit_effects::CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            user::ResourceWriter::Staff(staff)
                .ensure_in(txn, &[texture.user_id])
                .await?;
            deletion::delete_asset_on(
                txn,
                effects,
                texture_id,
                deletion::AssetDeletionGuard::AdminWardrobe,
                "admin texture library texture delete",
                state.clock(),
            )
            .await
        },
    )
    .await
    .map_err(TextureError::from)?;
    let Some((deleted_texture, deleted_bindings)) = deleted else {
        return Err(TextureError::with_detail(
            TextureErrorKind::NotFound,
            format!("texture library texture #{texture_id}"),
        ));
    };
    tracing::debug!(
        texture_id = deleted_texture.id,
        hash = %deleted_texture.hash,
        deleted_profile_binding_count = deleted_bindings.len(),
        "deleted admin texture library texture"
    );
    Ok(DeletedTextureLibraryTexture {
        texture: metadata,
        deleted_profile_binding_count: aster_forge_utils::numbers::usize_to_u64(
            deleted_bindings.len(),
            "deleted profile texture binding count",
        )
        .map_err(AsterError::from)
        .map_err(TextureError::from)?,
    })
}

/// The uploader of a texture under review, with its profile row, read in the review's
/// transaction. A texture's uploader is always an account of Yggdrasil's.
async fn uploader_on<C: sea_orm::ConnectionTrait>(
    txn: &C,
    accounts: &aster_forge_auth::accounts::AccountStore,
    user_id: i64,
) -> Result<AccountUser> {
    AccountUser::find(txn, accounts, aster_forge_auth::AccountId::new(user_id))
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::UserNotFound,
                format!("user #{user_id}"),
            )
        })
}
