//! Round-bound texture reports and their disposition.

use crate::db::repository::{
    account_profile_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
    minecraft_texture_report_repo, texture_blob_repo, texture_library_round_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::texture::validation::admin_texture_report;
use crate::services::texture::validation::{
    ensure_texture_library_enabled, normalize_admin_report_note, normalize_report_message,
    pending_admin_texture_report, require_report_transition, texture_report_info,
    texture_report_infos_by_reports,
};
use crate::services::user;
use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit};
use aster_forge_db::clock::WaitBound;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureLibraryRoundOrigin, yggdrasil::MinecraftTextureLibraryRoundStatus,
    yggdrasil::MinecraftTextureReportReason,
};
use chrono::{DateTime, Utc};

use crate::services::texture::*;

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
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + crate::runtime::AccountRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    user::ban::ensure_user_not_banned(
        state,
        reporter_user_id,
        capability::texture_library::INTERACT,
    )
    .await?;
    let message = normalize_report_message(message)?;
    let report = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<_> {
            // Lock the owner before the texture, the order uploads use, so
            // duplicate-pending checks for the same owner and content hash
            // serialize across other-model assets too.
            let owner_id = minecraft_texture_repo::find_by_id(txn, texture_id)
                .await?
                .map(|texture| texture.user_id)
                .ok_or_else(|| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::TextureReportTextureNotReportable,
                        "texture does not exist",
                    )
                })?;
            if account_profile_repo::lock_by_id(txn, owner_id)
                .await?
                .is_none()
            {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureReportTextureNotReportable,
                    "texture does not exist",
                ));
            }
            let texture = minecraft_texture_repo::lock_by_id(txn, texture_id)
                .await?
                .filter(|texture| texture.user_id == owner_id)
                .ok_or_else(|| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::TextureReportTextureNotReportable,
                        "texture does not exist",
                    )
                })?;
            let now = state.clock().now(&texture)?;
            let texture = texture.into_row();
            let round = texture_library_round_repo::find_active_by_texture(txn, texture_id)
                .await?
                .filter(|round| round.status == MinecraftTextureLibraryRoundStatus::Published)
                .ok_or_else(|| {
                    AsterError::validation_error_code(
                        crate::api::error_code::AsterErrorCode::TextureReportTextureNotReportable,
                        "texture is no longer published",
                    )
                })?;
            if texture.user_id == reporter_user_id {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureReportSelfReportNotAllowed,
                    "users cannot report their own texture library entries",
                ));
            }
            if minecraft_texture_report_repo::find_pending_for_reporter_and_content(
                txn,
                reporter_user_id,
                texture.user_id,
                &texture.hash,
            )
            .await?
            .is_some()
            {
                return Err(AsterError::validation_error_code(
                    crate::api::error_code::AsterErrorCode::TextureReportPendingExists,
                    "a pending report already exists for this texture",
                ));
            }
            match report_state::next(ReportState::Absent, ReportEvent::File) {
                ReportDecision::Next(transition)
                    if transition.state == ReportState::Pending
                        && transition.effects.contains(&ReportEffect::Insert) => {}
                ReportDecision::Next(_) | ReportDecision::Refused(_) => {
                    return Err(AsterError::internal_error(
                        "report filing transition is not an insert",
                    ));
                }
            }
            minecraft_texture_report_repo::create(
                txn,
                minecraft_texture_report_repo::CreateTextureReport {
                    texture_id,
                    round_id: round.id,
                    reporter_user_id,
                    reason,
                    message,
                },
                now,
            )
            .await
        },
    )
    .await?;
    let info = texture_report_info(state, &report, TextureImageUrlAudience::PublicLibrary).await?;
    tracing::debug!(
        report_id = info.id,
        texture_id = info.texture_id,
        user_id = reporter_user_id,
        "texture library report filed"
    );
    Ok(info)
}

/// Admin cursor listing over texture reports, filtered by the given filter
/// set; entries carry reporter, handler, and texture snapshots.
pub async fn list_admin_texture_library_reports_cursor<S>(
    state: &S,
    limit: PageLimit,
    filter: minecraft_texture_report_repo::AdminTextureReportListFilter,
    cursor: Option<(DateTime<Utc>, i64)>,
) -> Result<CursorPage<TextureReportInfo, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    let page = minecraft_texture_report_repo::list_cursor(state.reader_db(), limit, filter, cursor)
        .await?;
    let items =
        texture_report_infos_by_reports(state, &page.items, TextureImageUrlAudience::Admin).await?;
    tracing::debug!(
        returned = items.len(),
        total = page.total,
        "admin texture reports listed"
    );
    Ok(CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Loads a single texture report by id for the admin report view.
pub async fn get_admin_texture_library_report<S>(
    state: &S,
    report_id: i64,
) -> Result<TextureReportInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    let report = admin_texture_report(state, report_id).await?;
    texture_report_info(state, &report, TextureImageUrlAudience::Admin).await
}

/// Upholds a pending report: unpublishes the content the report currently
/// targets (when its round is still published), releases the target's profile
/// bindings when it is not otherwise published — upheld content must not stay
/// wearable — and marks the report accepted. Pending reports follow re-uploads
/// and resubmissions, so the target is re-read under the transaction and the
/// conditional write refuses to close a report whose target moved.
pub async fn accept_texture_library_report<S>(
    state: &S,
    handler_user_id: i64,
    report_id: i64,
    admin_note: Option<String>,
) -> Result<TextureReportInfo>
where
    S: CacheRuntimeState
        + crate::runtime::AccountRuntimeState
        + DatabaseRuntimeState
        + TextureStorageRuntimeState
        + RuntimeConfigRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_admin_report_note(admin_note)?;
    let mut report = pending_admin_texture_report(state, report_id, ReportEvent::Accept).await?;
    for _attempt in 0..3 {
        let expected_report_id = report.id;
        let expected_status = report.status;
        let expected_texture_id = report.texture_id;
        let expected_round_id = report.round_id;
        let accepted_status = require_report_transition(expected_status, ReportEvent::Accept)?
            .state
            .status()
            .ok_or_else(|| AsterError::internal_error("accepted report has no status"))?;
        let note_for_attempt = note.clone();
        let outcome = aster_forge_db::transaction::with_transaction_effects(
            state.writer_db(),
            crate::services::commit_effects::CommitEffects::new(state),
            async move |txn,
                        effects|
                        -> Result<
                Option<aster_yggdrasil_model::entities::minecraft_texture_report::Model>,
            > {
                let texture = minecraft_texture_repo::lock_by_id(txn, expected_texture_id).await?;
                let Some(current) =
                    minecraft_texture_report_repo::find_by_id(txn, expected_report_id).await?
                else {
                    return Err(AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureReportNotFound,
                        format!("texture report '{expected_report_id}'"),
                    ));
                };
                if current.status != expected_status
                    || current.texture_id != expected_texture_id
                    || current.round_id != expected_round_id
                {
                    return Ok(None);
                }
                let now = match &texture {
                    Some(texture) => state.clock().now(texture)?,
                    // No lock: the texture is gone, its moderation evidence survived as
                    // snapshot rows. The report's fenced UPDATE below is the only write.
                    None => state
                        .clock()
                        .now_unlocked(WaitBound::RowLocksOf("a texture report transaction"))?,
                };
                let Some(handled) = minecraft_texture_report_repo::handle(
                    txn,
                    current,
                    expected_texture_id,
                    expected_round_id,
                    minecraft_texture_report_repo::HandleTextureReport {
                        status: accepted_status,
                        admin_note: note_for_attempt.clone(),
                        handled_by_user_id: handler_user_id,
                        handled_at: now,
                    },
                )
                .await?
                else {
                    return Ok(None);
                };
                if texture.is_some() {
                    if let Some(round_id) = expected_round_id {
                        if let Some(round) =
                            texture_library_round_repo::find_by_id_locked(txn, round_id)
                                .await?
                                .filter(|round| round.texture_id == expected_texture_id)
                            && round.status == MinecraftTextureLibraryRoundStatus::Published
                        {
                            texture_library_round_repo::update_review(
                                txn,
                                round.id,
                                MinecraftTextureLibraryRoundStatus::Withdrawn,
                                MinecraftTextureLibraryRoundStatus::Published,
                                round.submitted_at,
                                now,
                                Some(handler_user_id),
                                note_for_attempt.as_deref(),
                            )
                            .await?
                            .ok_or_else(|| {
                                AsterError::validation_error_code(
                                    crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending,
                                    "reported round changed during handling",
                                )
                            })?;
                        }
                    } else {
                        // An inherited report on an asset that never entered
                        // the library has no round to withdraw; record a
                        // takedown round so re-binding stays refused until a
                        // fresh submission is reviewed. A newer Published
                        // round is still protected.
                        let latest = texture_library_round_repo::find_latest_by_texture(
                            txn,
                            expected_texture_id,
                        )
                        .await?;
                        let needs_takedown_round = latest.as_ref().is_none_or(|round| {
                            !matches!(
                                round.status,
                                MinecraftTextureLibraryRoundStatus::Published
                                    | MinecraftTextureLibraryRoundStatus::Withdrawn
                            )
                        });
                        if needs_takedown_round {
                            let created = texture_library_round_repo::create_round(
                                txn,
                                expected_texture_id,
                                MinecraftTextureLibraryRoundOrigin::AdminTakedown,
                                MinecraftTextureLibraryRoundStatus::Withdrawn,
                                now,
                                Some(now),
                            )
                            .await?;
                            texture_library_round_repo::update_review(
                                txn,
                                created.id,
                                MinecraftTextureLibraryRoundStatus::Withdrawn,
                                MinecraftTextureLibraryRoundStatus::Withdrawn,
                                created.submitted_at,
                                now,
                                Some(handler_user_id),
                                note_for_attempt.as_deref(),
                            )
                            .await?;
                        }
                    }
                    // The upheld verdict closes the wearing loop whatever the
                    // target's round state: a withdrawn or never-submitted
                    // target still has bindings to release. A newer reviewed
                    // publication that is currently Published is the one
                    // escape this report must not touch.
                    let texture_currently_published =
                        texture_library_round_repo::find_latest_by_texture(
                            txn,
                            expected_texture_id,
                        )
                        .await?
                        .is_some_and(|latest| {
                            latest.status == MinecraftTextureLibraryRoundStatus::Published
                        });
                    if !texture_currently_published {
                        let released = minecraft_profile_texture_repo::delete_by_texture_id(
                            txn,
                            expected_texture_id,
                        )
                        .await?;
                        for binding in &released {
                            effects.invalidate_profile_textures(binding.binding.profile_id);
                        }
                        tracing::debug!(
                            texture_id = expected_texture_id,
                            released_profile_binding_count = released.len(),
                            "upheld report released profile bindings of the taken-down texture"
                        );
                    }
                }
                schedule_evidence_blob_cleanup_if_unresolved(txn, effects, &handled.texture_hash)
                    .await?;
                Ok(Some(handled))
            },
        )
        .await?;
        if let Some(handled) = outcome {
            let info = texture_report_info(state, &handled, TextureImageUrlAudience::Admin).await?;
            tracing::debug!(
                report_id = info.id,
                texture_id = info.texture_id,
                handler_user_id,
                outcome = "accepted",
                "texture library report handled"
            );
            return Ok(info);
        }
        report = pending_admin_texture_report(state, report_id, ReportEvent::Accept).await?;
    }
    Err(AsterError::validation_error_code(
        crate::api::error_code::AsterErrorCode::TextureReportNotPending,
        "texture report target changed repeatedly",
    ))
}

/// Marks a pending public-library texture report as rejected on behalf of the
/// given admin user, returning the handled report. Fails if the texture
/// library feature is disabled or the report is not pending.
pub async fn reject_texture_library_report<S>(
    state: &S,
    handler_user_id: i64,
    report_id: i64,
    admin_note: Option<String>,
) -> Result<TextureReportInfo>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + crate::runtime::AccountRuntimeState
        + TextureStorageRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let note = normalize_admin_report_note(admin_note)?;
    let mut report = pending_admin_texture_report(state, report_id, ReportEvent::Reject).await?;
    for _attempt in 0..3 {
        let expected_report_id = report.id;
        let expected_status = report.status;
        let expected_texture_id = report.texture_id;
        let expected_round_id = report.round_id;
        let rejected_status = require_report_transition(expected_status, ReportEvent::Reject)?
            .state
            .status()
            .ok_or_else(|| AsterError::internal_error("rejected report has no status"))?;
        let note_for_attempt = note.clone();
        let handled_at = state
            .clock()
            .now_unlocked(WaitBound::RowLocksOf("a texture report transaction"))?;
        let outcome = aster_forge_db::transaction::with_transaction_effects(
            state.writer_db(),
            crate::services::commit_effects::CommitEffects::new(state),
            async move |txn, effects| -> Result<Option<_>> {
                let Some(current) =
                    minecraft_texture_report_repo::find_by_id(txn, expected_report_id).await?
                else {
                    return Err(AsterError::record_not_found_code(
                        crate::api::error_code::AsterErrorCode::TextureReportNotFound,
                        format!("texture report '{expected_report_id}'"),
                    ));
                };
                if current.status != expected_status
                    || current.texture_id != expected_texture_id
                    || current.round_id != expected_round_id
                {
                    return Ok(None);
                }
                let Some(handled) = minecraft_texture_report_repo::handle(
                    txn,
                    current,
                    expected_texture_id,
                    expected_round_id,
                    minecraft_texture_report_repo::HandleTextureReport {
                        status: rejected_status,
                        admin_note: note_for_attempt,
                        handled_by_user_id: handler_user_id,
                        handled_at,
                    },
                )
                .await?
                else {
                    return Ok(None);
                };
                schedule_evidence_blob_cleanup_if_unresolved(txn, effects, &handled.texture_hash)
                    .await?;
                Ok(Some(handled))
            },
        )
        .await?;
        if let Some(handled) = outcome {
            let info = texture_report_info(state, &handled, TextureImageUrlAudience::Admin).await?;
            tracing::debug!(
                report_id = info.id,
                texture_id = info.texture_id,
                handler_user_id,
                outcome = "rejected",
                "texture library report handled"
            );
            return Ok(info);
        }
        report = pending_admin_texture_report(state, report_id, ReportEvent::Reject).await?;
    }
    Err(AsterError::validation_error_code(
        crate::api::error_code::AsterErrorCode::TextureReportNotPending,
        "texture report target changed repeatedly",
    ))
}

/// Applies the report state machine's `Inherit` transition to every pending
/// report for one content identity (owner + hash): unresolved reports move to
/// the content's new texture asset (and publication round, when one exists)
/// instead of the content starting clean. Resolved reports stay historical.
pub(crate) async fn inherit_pending_reports_for_content_on<
    C: aster_forge_db::transaction::InTransaction,
>(
    txn: &C,
    owner_user_id: i64,
    texture_hash: &str,
    texture_id: i64,
    round_id: Option<i64>,
    now: DateTime<Utc>,
) -> Result<u64> {
    match report_state::next(ReportState::Pending, ReportEvent::Inherit) {
        ReportDecision::Next(transition)
            if transition.state == ReportState::Pending
                && transition.effects.contains(&ReportEffect::RebindContent) => {}
        ReportDecision::Next(_) | ReportDecision::Refused(_) => {
            return Err(AsterError::internal_error(
                "report inheritance transition is not a pending rebound",
            ));
        }
    }
    minecraft_texture_report_repo::inherit_pending_for_content(
        txn,
        owner_user_id,
        texture_hash,
        texture_id,
        round_id,
        now,
    )
    .await
}

/// Once the last pending report for `texture_hash` is resolved, schedule the
/// retained blob generation for cleanup: the post-commit effect deletes it
/// only when no live asset references it anymore.
async fn schedule_evidence_blob_cleanup_if_unresolved<
    C: aster_forge_db::transaction::InTransaction,
>(
    txn: &C,
    effects: &mut crate::services::commit_effects::CommitEffects,
    texture_hash: &str,
) -> Result<()> {
    if minecraft_texture_report_repo::hash_has_pending_report(txn, texture_hash).await? {
        return Ok(());
    }
    if let Some(blob) = texture_blob_repo::find_active_by_hash(txn, texture_hash).await? {
        effects.cleanup_blob_after_commit(blob.id, "report resolved");
    }
    Ok(())
}
