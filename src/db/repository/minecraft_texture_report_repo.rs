//! Repository helpers for public texture library reports.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit, SortOrder};
use aster_forge_db::lock::{Locked, LockedOne, LockingSelect};
use aster_forge_db::sort::{after_value, order_by_column_with_id};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::minecraft_texture;
use aster_yggdrasil_model::entities::minecraft_texture_report::{
    self, Entity as MinecraftTextureReport,
};
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureEvidence, yggdrasil::MinecraftTextureReportReason,
    yggdrasil::MinecraftTextureReportStatus,
};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
};

/// Input for submitting a report against a public texture library entry.
#[derive(Debug, Clone)]
pub struct CreateTextureReport {
    /// Texture being reported.
    pub texture_id: i64,
    /// Publication round seen by the reporter.
    pub round_id: i64,
    /// User submitting the report.
    pub reporter_user_id: i64,
    /// Reported violation category.
    pub reason: MinecraftTextureReportReason,
    /// Free-form explanation supplied by the reporter.
    pub message: Option<String>,
}

/// Optional filters for the admin report list; all set filters combine with AND.
#[derive(Debug, Clone, Default)]
pub struct AdminTextureReportListFilter {
    /// Restricts results to one handling status when set.
    pub status: Option<MinecraftTextureReportStatus>,
    /// Restricts results to one report reason when set.
    pub reason: Option<MinecraftTextureReportReason>,
    /// Restricts results to reports against this texture when set.
    pub texture_id: Option<i64>,
}

/// Resolution applied when an admin handles a report.
#[derive(Debug, Clone)]
pub struct HandleTextureReport {
    /// Outcome status (e.g. resolved, dismissed) replacing the pending state.
    pub status: MinecraftTextureReportStatus,
    /// Note the admin attaches to the resolution.
    pub admin_note: Option<String>,
    /// Admin user applying the resolution.
    pub handled_by_user_id: i64,
    /// Instant recorded as the resolution time.
    pub handled_at: DateTime<Utc>,
}

/// Inserts a new texture report in `Pending` status, capturing the texture's
/// moderation evidence snapshot so the report survives texture deletion.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    input: CreateTextureReport,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<minecraft_texture_report::Model> {
    let evidence =
        crate::db::repository::minecraft_texture_repo::evidence_snapshot(db, input.texture_id)
            .await?
            .ok_or_else(|| {
                AsterError::record_not_found(format!("texture #{}", input.texture_id))
            })?;
    minecraft_texture_report::ActiveModel {
        texture_id: Set(input.texture_id),
        round_id: Set(Some(input.round_id)),
        texture_hash: Set(evidence.hash),
        texture_owner_user_id: Set(evidence.owner_user_id),
        texture_type: Set(evidence.texture_type),
        texture_model: Set(evidence.texture_model),
        texture_display_name: Set(evidence.display_name),
        reporter_user_id: Set(input.reporter_user_id),
        reason: Set(input.reason),
        message: Set(input.message),
        status: Set(MinecraftTextureReportStatus::Pending),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Loads a report by id.
///
/// Returns `None` when no report with that id exists.
pub async fn find_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
) -> Result<Option<minecraft_texture_report::Model>> {
    MinecraftTextureReport::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Finds the reporter's still-pending report against one content identity
/// (owner + content hash), so a re-upload or resubmission cannot escape an
/// open report through a new texture row.
pub async fn find_pending_for_reporter_and_content<C: InTransaction>(
    db: &C,
    reporter_user_id: i64,
    owner_user_id: i64,
    texture_hash: &str,
) -> Result<Option<minecraft_texture_report::Model>> {
    MinecraftTextureReport::find()
        .filter(minecraft_texture_report::Column::ReporterUserId.eq(reporter_user_id))
        .filter(minecraft_texture_report::Column::TextureOwnerUserId.eq(owner_user_id))
        .filter(minecraft_texture_report::Column::TextureHash.eq(texture_hash))
        .filter(minecraft_texture_report::Column::Status.eq(MinecraftTextureReportStatus::Pending))
        .one_for_update(db)
        .await
        .map(LockedOne::into_option)
        .map(|locked| locked.map(Locked::into_row))
        .map_aster_err(AsterError::database_operation)
}

/// Whether any pending report still needs the bytes of `texture_hash`.
/// Blob and preview cleanup keep the stored object while this holds so
/// moderators can view the reported image after the uploader (or an admin)
/// deletes the texture.
pub async fn hash_has_pending_report<C: ConnectionTrait>(
    db: &C,
    texture_hash: &str,
) -> Result<bool> {
    let pending = MinecraftTextureReport::find()
        .filter(minecraft_texture_report::Column::TextureHash.eq(texture_hash))
        .filter(minecraft_texture_report::Column::Status.eq(MinecraftTextureReportStatus::Pending))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(pending > 0)
}

/// Latest report evidence snapshot recorded for `texture_id`, if one exists.
pub async fn latest_evidence_for_texture<C: ConnectionTrait>(
    db: &C,
    texture_id: i64,
) -> Result<Option<MinecraftTextureEvidence>> {
    let report = MinecraftTextureReport::find()
        .filter(minecraft_texture_report::Column::TextureId.eq(texture_id))
        .order_by_desc(minecraft_texture_report::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(report.map(|report| MinecraftTextureEvidence {
        hash: report.texture_hash,
        owner_user_id: report.texture_owner_user_id,
        texture_type: report.texture_type,
        texture_model: report.texture_model,
        display_name: report.texture_display_name,
    }))
}

/// Re-targets pending reports for one content identity (owner + hash) to the
/// given texture asset and optional publication round. Only reports already
/// targeting `texture_id` (a resubmission of the same asset) or orphaned by a
/// hard-deleted texture follow; a report still targeting another live asset
/// with the same hash and owner (for example the other skin model) stays there
/// so accepting it can still take that published asset down. Resolved reports
/// stay historical evidence on their original target. The conditional UPDATE
/// only moves pending rows, so a concurrent admin decision keeps its verdict.
pub async fn inherit_pending_for_content<C: ConnectionTrait>(
    db: &C,
    owner_user_id: i64,
    texture_hash: &str,
    texture_id: i64,
    round_id: Option<i64>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<u64> {
    use sea_orm::sea_query::Expr;
    #[expect(
        clippy::disallowed_methods,
        reason = "one conditional UPDATE moves unresolved reports to the new content target while a concurrent admin decision keeps its verdict (AsterForge #543)"
    )]
    let outcome = MinecraftTextureReport::update_many()
        .col_expr(
            minecraft_texture_report::Column::TextureId,
            Expr::value(texture_id),
        )
        .col_expr(
            minecraft_texture_report::Column::RoundId,
            Expr::value(round_id),
        )
        .col_expr(
            minecraft_texture_report::Column::UpdatedAt,
            Expr::value(now),
        )
        .filter(minecraft_texture_report::Column::TextureOwnerUserId.eq(owner_user_id))
        .filter(minecraft_texture_report::Column::TextureHash.eq(texture_hash))
        .filter(minecraft_texture_report::Column::Status.eq(MinecraftTextureReportStatus::Pending))
        .filter(
            sea_orm::Condition::any()
                .add(minecraft_texture_report::Column::TextureId.eq(texture_id))
                .add(
                    minecraft_texture_report::Column::TextureId.not_in_subquery(
                        sea_orm::sea_query::Query::select()
                            .column(minecraft_texture::Column::Id)
                            .from(minecraft_texture::Entity)
                            .to_owned(),
                    ),
                ),
        )
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(outcome.rows_affected)
}

/// Paginates reports using a keyset cursor over `(created_at, id)`, newest first, with the
/// given filters.
///
/// `limit` is the page size; `after` is the cursor of the last item of the previous page.
/// The page carries the filtered total and a next cursor, which is absent on the last page.
pub async fn list_cursor<C: ConnectionTrait>(
    db: &C,
    limit: PageLimit,
    filter: AdminTextureReportListFilter,
    after: Option<(DateTime<Utc>, i64)>,
) -> Result<CursorPage<minecraft_texture_report::Model, DateTimeIdCursor>> {
    let mut query = filtered_query(filter);
    let total = query
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    if let Some((created_at, id)) = after {
        query = query.filter(after_value(
            minecraft_texture_report::Column::CreatedAt,
            minecraft_texture_report::Column::Id,
            created_at,
            id,
            SortOrder::Desc,
        ));
    }

    let items = order_by_column_with_id(
        query,
        minecraft_texture_report::Column::CreatedAt,
        SortOrder::Desc,
        minecraft_texture_report::Column::Id,
    )
    .limit(limit.overfetch())
    .all(db)
    .await
    .map_aster_err(AsterError::database_operation)?;
    Ok(CursorPage::from_overfetch(items, total, limit, |report| {
        DateTimeIdCursor {
            value: report.created_at,
            id: report.id,
        }
    }))
}

/// Applies an admin resolution to a single report row and returns the updated model.
/// Resolves one report, recording the decision, handler, and timestamp.
/// The `UPDATE` is conditional (`status = pending` and the expected content
/// target) so a decision made on a stale snapshot cannot close a report that
/// was resolved or re-targeted concurrently. Returns `None` when zero rows
/// matched.
pub async fn handle<C: ConnectionTrait>(
    db: &C,
    report: minecraft_texture_report::Model,
    expected_texture_id: i64,
    expected_round_id: Option<i64>,
    input: HandleTextureReport,
) -> Result<Option<minecraft_texture_report::Model>> {
    use sea_orm::sea_query::Expr;
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row's fenced write: the fence condition is the arbitration, re-evaluated by the one statement (AsterForge #543)"
    )]
    let outcome = MinecraftTextureReport::update_many()
        .col_expr(
            minecraft_texture_report::Column::Status,
            Expr::value(input.status.as_str()),
        )
        .col_expr(
            minecraft_texture_report::Column::AdminNote,
            Expr::value(input.admin_note),
        )
        .col_expr(
            minecraft_texture_report::Column::HandledByUserId,
            Expr::value(Some(input.handled_by_user_id)),
        )
        .col_expr(
            minecraft_texture_report::Column::HandledAt,
            Expr::value(Some(input.handled_at)),
        )
        .col_expr(
            minecraft_texture_report::Column::UpdatedAt,
            Expr::value(Some(input.handled_at)),
        )
        .filter(minecraft_texture_report::Column::Id.eq(report.id))
        .filter(minecraft_texture_report::Column::Status.eq(MinecraftTextureReportStatus::Pending))
        .filter(minecraft_texture_report::Column::TextureId.eq(expected_texture_id))
        .filter(match expected_round_id {
            Some(round_id) => minecraft_texture_report::Column::RoundId.eq(round_id),
            None => minecraft_texture_report::Column::RoundId.is_null(),
        })
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if outcome.rows_affected == 0 {
        return Ok(None);
    }
    MinecraftTextureReport::find_by_id(report.id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Resolves every pending report filed against one library round at once,
/// returning how many rows this call resolved.
///
/// Used when a decision on that publication (unpublish) closes its open
/// reports. Reports bound to other rounds of the same texture stay pending
/// for their own decision. The
/// resolution is a single conditional `UPDATE` (`status = pending`), so a
/// concurrent per-report resolution that landed between the caller's read
/// and this write keeps its decision and audit fields instead of being
/// overwritten by a stale loop. Not transactional — wrap in a transaction
/// when atomicity matters.
pub async fn handle_pending_for_round<C: ConnectionTrait>(
    db: &C,
    round_id: i64,
    input: HandleTextureReport,
) -> Result<u64> {
    use sea_orm::sea_query::Expr;
    #[expect(
        clippy::disallowed_methods,
        reason = "one conditional UPDATE is the documented concurrency design: a concurrent per-report resolution keeps its decision instead of a stale loop overwriting it (AsterForge #543)"
    )]
    let outcome = MinecraftTextureReport::update_many()
        .col_expr(
            minecraft_texture_report::Column::Status,
            Expr::value(input.status.as_str()),
        )
        .col_expr(
            minecraft_texture_report::Column::AdminNote,
            Expr::value(input.admin_note),
        )
        .col_expr(
            minecraft_texture_report::Column::HandledByUserId,
            Expr::value(Some(input.handled_by_user_id)),
        )
        .col_expr(
            minecraft_texture_report::Column::HandledAt,
            Expr::value(Some(input.handled_at)),
        )
        .col_expr(
            minecraft_texture_report::Column::UpdatedAt,
            Expr::value(Some(input.handled_at)),
        )
        .filter(minecraft_texture_report::Column::RoundId.eq(round_id))
        .filter(minecraft_texture_report::Column::Status.eq(MinecraftTextureReportStatus::Pending))
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(outcome.rows_affected)
}

fn filtered_query(
    filter: AdminTextureReportListFilter,
) -> sea_orm::Select<minecraft_texture_report::Entity> {
    let mut query = MinecraftTextureReport::find();

    if let Some(status) = filter.status {
        query = query.filter(minecraft_texture_report::Column::Status.eq(status));
    }
    if let Some(reason) = filter.reason {
        query = query.filter(minecraft_texture_report::Column::Reason.eq(reason));
    }
    if let Some(texture_id) = filter.texture_id {
        query = query.filter(minecraft_texture_report::Column::TextureId.eq(texture_id));
    }

    query
}
