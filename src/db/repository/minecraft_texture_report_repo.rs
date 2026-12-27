//! Repository helpers for public texture library reports.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit};
use aster_yggdrasil_model::entities::minecraft_texture_report::{
    self, Entity as MinecraftTextureReport,
};
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureReportReason, yggdrasil::MinecraftTextureReportStatus,
};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Set,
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

/// Inserts a new texture report in `Pending` status.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    input: CreateTextureReport,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<minecraft_texture_report::Model> {
    minecraft_texture_report::ActiveModel {
        texture_id: Set(input.texture_id),
        round_id: Set(Some(input.round_id)),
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

/// Finds the reporter's still-pending report against a texture.
///
/// Used to prevent duplicate open reports; returns `None` when the reporter has no pending
/// report for that texture.
pub async fn find_pending_for_reporter_and_texture<C: ConnectionTrait>(
    db: &C,
    reporter_user_id: i64,
    texture_id: i64,
) -> Result<Option<minecraft_texture_report::Model>> {
    MinecraftTextureReport::find()
        .filter(minecraft_texture_report::Column::ReporterUserId.eq(reporter_user_id))
        .filter(minecraft_texture_report::Column::TextureId.eq(texture_id))
        .filter(minecraft_texture_report::Column::Status.eq(MinecraftTextureReportStatus::Pending))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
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
        query = query.filter(
            Condition::any()
                .add(minecraft_texture_report::Column::CreatedAt.lt(created_at))
                .add(
                    Condition::all()
                        .add(minecraft_texture_report::Column::CreatedAt.eq(created_at))
                        .add(minecraft_texture_report::Column::Id.lt(id)),
                ),
        );
    }

    let items = query
        .order_by_desc(minecraft_texture_report::Column::CreatedAt)
        .order_by_desc(minecraft_texture_report::Column::Id)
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
/// The `UPDATE` is conditional (`status = pending`) so a decision made on a
/// stale pending snapshot cannot overwrite a concurrent resolution (e.g. a
/// rejection being flipped to accepted, with its audit fields lost).
/// Returns `None` when zero rows matched (the report was resolved
/// concurrently or is no longer pending).
pub async fn handle<C: ConnectionTrait>(
    db: &C,
    report: minecraft_texture_report::Model,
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
