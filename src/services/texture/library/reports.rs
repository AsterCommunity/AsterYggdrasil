//! Round-bound texture reports and their disposition.

use crate::db::repository::{
    minecraft_profile_texture_repo, minecraft_texture_repo, minecraft_texture_report_repo,
    texture_library_round_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::texture::validation::admin_texture_report;
use crate::services::texture::validation::{
    ensure_texture_library_enabled, normalize_admin_report_note, normalize_report_message,
    pending_admin_texture_report, texture_report_info, texture_report_infos_by_reports,
};
use crate::services::user;
use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit};
use aster_forge_db::clock::WaitBound;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureLibraryRoundStatus, yggdrasil::MinecraftTextureReportReason,
    yggdrasil::MinecraftTextureReportStatus,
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
            let texture = minecraft_texture_repo::lock_by_id(txn, texture_id)
                .await?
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
            if minecraft_texture_report_repo::find_pending_for_reporter_and_texture(
                txn,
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

/// Upholds a pending report: unpublishes the reported texture (resetting it
/// to private with the admin note), releases its profile bindings — upheld
/// content is violating content and must not stay wearable, the same
/// loop-closing takedown the admin unpublish performs — and marks the report
/// accepted.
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
    let report = pending_admin_texture_report(state, report_id).await?;
    let report_texture_id = report.texture_id;
    let note = normalize_admin_report_note(admin_note)?;
    // The takedown and the report disposition commit together. The asset
    // row is locked first (shared lock order with the submission path), then
    // the report's own round is read under lock. When that round is still
    // published it is withdrawn by a conditional review update; if the update
    // matches nothing the transaction rolls back and the report stays
    // pending. When the round is already withdrawn, gone, or the report has
    // no round, the report is accepted without taking anything down: an old
    // report resolves its own publication only and never touches a newer one.
    let report =
        aster_forge_db::transaction::with_transaction_effects(
            state.writer_db(),
            crate::services::commit_effects::CommitEffects::new(state),
            async move |txn,
                        effects|
                        -> Result<
                aster_yggdrasil_model::entities::minecraft_texture_report::Model,
            > {
                let texture = minecraft_texture_repo::lock_by_id(txn, report.texture_id).await?;
                let now = match &texture {
                    Some(texture) => state.clock().now(texture)?,
                    // No lock: the texture is gone, and its rounds with it (their foreign key
                    // restricts its deletion), so nothing is taken down and nothing more is
                    // locked. The report's fenced UPDATE below is the only write, as in
                    // rejection; waiting for the report's writers only ages the stamp.
                    None => state
                        .clock()
                        .now_unlocked(WaitBound::RowLocksOf("a texture report transaction"))?,
                };
                // An old report may resolve its own publication only. It
                // must never take down a newer reviewed publication.
                if texture.is_some()
                    && let Some(round_id) = report.round_id
                    && let Some(round) =
                        texture_library_round_repo::find_by_id_locked(txn, round_id)
                            .await?
                            .filter(|round| round.texture_id == report.texture_id)
                {
                    if round.status == MinecraftTextureLibraryRoundStatus::Published {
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
                        .ok_or_else(|| {
                            AsterError::validation_error_code(
                                crate::api::error_code::AsterErrorCode::TextureLibraryTextureNotPending,
                                "reported round changed during handling",
                            )
                        })?;
                    }
                    // The upheld verdict closes the wearing loop whatever the
                    // round's fate since filing: a round the user withdrew in
                    // between still leaves the bindings intact by design, and
                    // acceptance is what rules the content violating. The only
                    // escape is a NEWER round that is currently Published —
                    // that publication is a later reviewed decision this old
                    // report must not touch, so its wearers stay equipped.
                    // Releases run under the held asset lock and evict the
                    // affected profiles' cached textures properties.
                    let texture_currently_published =
                        texture_library_round_repo::find_latest_by_texture(txn, report.texture_id)
                            .await?
                            .is_some_and(|latest| {
                                latest.status == MinecraftTextureLibraryRoundStatus::Published
                            });
                    if !texture_currently_published {
                        let released = minecraft_profile_texture_repo::delete_by_texture_id(
                            txn,
                            report.texture_id,
                        )
                        .await?;
                        for binding in &released {
                            effects.invalidate_profile_textures(binding.binding.profile_id);
                        }
                        tracing::debug!(
                            texture_id = report.texture_id,
                            released_profile_binding_count = released.len(),
                            "upheld report released profile bindings of the taken-down texture"
                        );
                    }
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
    let info = texture_report_info(state, &report, TextureImageUrlAudience::Admin).await?;
    tracing::debug!(
        report_id = info.id,
        texture_id = report_texture_id,
        handler_user_id,
        outcome = "accepted",
        "texture library report handled"
    );
    Ok(info)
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
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::AccountRuntimeState,
{
    ensure_texture_library_enabled(state)?;
    let report = pending_admin_texture_report(state, report_id).await?;
    // The conditional UPDATE only lands while the report is still pending;
    // a concurrent resolution surfaces as a friendly not-pending error.
    let report = minecraft_texture_report_repo::handle(
        state.writer_db(),
        report,
        minecraft_texture_report_repo::HandleTextureReport {
            status: MinecraftTextureReportStatus::Rejected,
            admin_note: normalize_admin_report_note(admin_note)?,
            handled_by_user_id: handler_user_id,
            // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
            handled_at: state
                .clock()
                .now_unlocked(WaitBound::RowLocksOf("a texture report transaction"))?,
        },
    )
    .await?
    .ok_or_else(|| {
        AsterError::validation_error_code(
            crate::api::error_code::AsterErrorCode::TextureReportNotPending,
            "texture report was resolved concurrently",
        )
    })?;
    let info = texture_report_info(state, &report, TextureImageUrlAudience::Admin).await?;
    tracing::debug!(
        report_id = info.id,
        texture_id = info.texture_id,
        handler_user_id,
        outcome = "rejected",
        "texture library report handled"
    );
    Ok(info)
}
