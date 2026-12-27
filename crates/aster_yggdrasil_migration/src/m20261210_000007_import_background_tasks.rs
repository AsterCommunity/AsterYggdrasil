//! Move the background tasks into Forge's `aster_forge_tasks`, and the finished-task retention
//! from hours to days.
//!
//! Runs after the Forge migrations (which create the task table) and the system config import
//! (`m20261210_000001`, which moved the settings into `aster_forge_system_config`).
//!
//! **Tasks.** `aster_forge_tasks::legacy::import_tasks` copies every task of the legacy
//! `background_tasks` table under the namespace `com.astercosm.yggdrasil`, keeping ids, tokens,
//! statuses, attempts, steps, saved state, results and times, with `creator_user_id` as the
//! subject `user:<id>`. It checks first that no other namespace holds a copied id, copies in one
//! transaction and verifies the row count, rolling back otherwise. The scheduled-run history
//! (kind `system_runtime`) is not copied: the scheduled task status rows replace it. The only
//! queued kind, `texture_preview_generate`, keeps its wire name, so its tasks run unchanged.
//! Then the legacy table is dropped; nothing references it.
//!
//! **Retention.** `task_retention_hours` becomes `task_retention_days` (Forge's `RetentionDays`,
//! where 0 keeps the tasks forever). Master read the stored value as an `i64` and ran 24 hours
//! unless it was positive, so a positive value of `h` hours becomes `ceil(h / 24)` days (capped
//! at the type's 36,500), and anything else, which master replaced with its default, becomes 1
//! day. A key that is not stored stays absent (the 1-day default applies). The old key is
//! deleted. Each converted value is logged at INFO with its old and new value.

use aster_forge_tasks::legacy::{LegacyTaskTable, SubjectColumn, import_tasks};
use aster_forge_utils::reverse_dns::ReverseDns;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

const LEGACY_TASKS: LegacyTaskTable = LegacyTaskTable {
    table: "background_tasks",
    namespace: ReverseDns::new("com.astercosm.yggdrasil"),
    subject: &[SubjectColumn::new("creator_user_id", "user:")],
};

const CONFIG_TABLE: &str = "aster_forge_system_config";
const HOURS_KEY: &str = "task_retention_hours";
const DAYS_KEY: &str = "task_retention_days";
/// How much of an old value the INFO line shows: a stored value can be any text.
const OLD_VALUE_LOG_CHARS: usize = 64;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        convert_retention(manager.get_connection()).await?;
        import_tasks(manager, &LEGACY_TASKS).await?;
        if manager.has_table(LEGACY_TASKS.table).await? {
            manager
                .drop_table(
                    Table::drop()
                        .table(Alias::new(LEGACY_TASKS.table))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the background task import is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}

/// Replaces a stored `task_retention_hours` with the `task_retention_days` master's reading of
/// it gives, as the module describes. One statement each, so a rerun after a crash between them
/// finds the old key gone or the new one present.
async fn convert_retention(db: &impl ConnectionTrait) -> Result<(), DbErr> {
    let Some(old) = stored(db, HOURS_KEY).await? else {
        return Ok(());
    };
    let old_logged = old.chars().take(OLD_VALUE_LOG_CHARS).collect::<String>();
    if let Some(kept) = stored(db, DAYS_KEY).await? {
        // A stored day value wins; the hours are only deleted.
        #[expect(
            clippy::disallowed_methods,
            reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
        )]
        let delete = Query::delete()
            .from_table(Alias::new(CONFIG_TABLE))
            .and_where(Expr::col(Alias::new("key")).eq(HOURS_KEY))
            .to_owned();
        db.execute(&delete).await?;
        tracing::info!(
            old_key = HOURS_KEY,
            old = %old_logged,
            key = DAYS_KEY,
            kept = %kept.chars().take(OLD_VALUE_LOG_CHARS).collect::<String>(),
            "deleted the hour retention; the stored day retention is kept"
        );
        return Ok(());
    }
    let days = retention_days(&old).to_string();
    // The row keeps its id and type; startup's `ensure_defaults` writes the new key's category
    // and description.
    // A migration step has no process clock (MigrationTrait::up gets only the schema manager):
    // it reads the system clock through Forge's Clock.
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .map_err(|problem| DbErr::Custom(problem.to_string()))?;
    #[expect(
        clippy::disallowed_methods,
        reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
    )]
    let rename = Query::update()
        .table(Alias::new(CONFIG_TABLE))
        .value(Alias::new("key"), DAYS_KEY)
        .value(Alias::new("value"), days.clone())
        .value(Alias::new("updated_at"), now)
        .and_where(Expr::col(Alias::new("key")).eq(HOURS_KEY))
        .to_owned();
    db.execute(&rename).await?;
    tracing::info!(
        old_key = HOURS_KEY,
        old = %old_logged,
        key = DAYS_KEY,
        new = %days,
        "converted the finished-task retention from hours to days"
    );
    Ok(())
}

async fn stored(db: &impl ConnectionTrait, key: &str) -> Result<Option<String>, DbErr> {
    let select = Query::select()
        .column(Alias::new("value"))
        .from(Alias::new(CONFIG_TABLE))
        .and_where(Expr::col(Alias::new("key")).eq(key))
        .to_owned();
    db.query_one(&select)
        .await?
        .map(|row| row.try_get_by_index(0))
        .transpose()
}

/// Master parsed the hours as an `i64` (untrimmed) and ran 24 hours unless they were positive.
fn retention_days(hours: &str) -> u64 {
    hours
        .parse::<i64>()
        .ok()
        .filter(|hours| *hours > 0)
        .map(i64::unsigned_abs)
        .map_or(1, |hours| Ord::min(hours.div_ceil(24), 36_500))
}

#[cfg(test)]
mod tests;
