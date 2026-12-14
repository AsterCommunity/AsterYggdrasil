//! Keep what master ran for two stored maintenance settings whose type Forge's upkeep now owns.
//!
//! Runs after the system config import (`m20261210_000001`), over Forge's
//! `aster_forge_system_config`. A key that is not stored is left absent (its default applies).
//!
//! - `audit_log_retention_days` becomes Forge's `RetentionDays`, where 0 keeps the records
//!   forever. Master read only a positive integer and ran 90 days for anything else, so 0,
//!   negative, non-integer and unreadable values become `90`; a positive one is kept, capped at
//!   the type's 36,500 days.
//! - `maintenance_cleanup_interval_secs` becomes Forge's `UpkeepInterval`, 60 to 86,400 seconds.
//!   A positive integer is clamped into that range; anything else becomes `3600`, the default
//!   master ran for a missing or non-positive value.
//!
//! Every changed value is logged at INFO with its key, old and new value. These settings hold no
//! secret.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

const TABLE: &str = "aster_forge_system_config";
const AUDIT_RETENTION_KEY: &str = "audit_log_retention_days";
const INTERVAL_KEY: &str = "maintenance_cleanup_interval_secs";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for (key, repair) in [
            (AUDIT_RETENTION_KEY, audit_retention as fn(&str) -> String),
            (INTERVAL_KEY, maintenance_interval),
        ] {
            let select = Query::select()
                .column(Alias::new("value"))
                .from(Alias::new(TABLE))
                .and_where(Expr::col(Alias::new("key")).eq(key))
                .to_owned();
            let Some(row) = db.query_one(&select).await? else {
                continue;
            };
            let old: String = row.try_get_by_index(0)?;
            let new = repair(&old);
            if new == old {
                continue;
            }
            let update = Query::update()
                .table(Alias::new(TABLE))
                .value(Alias::new("value"), new.clone())
                .and_where(Expr::col(Alias::new("key")).eq(key))
                .to_owned();
            db.execute(&update).await?;
            tracing::info!(key, old = %old, new = %new, "repaired a stored maintenance setting");
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the maintenance settings repair is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}

/// Master's positive integer, or `None` for what it read as missing.
fn positive(value: &str) -> Option<u64> {
    value.trim().parse::<u64>().ok().filter(|&value| value > 0)
}

fn audit_retention(value: &str) -> String {
    positive(value)
        .map_or(90, |days| Ord::min(days, 36_500))
        .to_string()
}

fn maintenance_interval(value: &str) -> String {
    positive(value)
        .map_or(3600, |secs| Ord::clamp(secs, 60, 86_400))
        .to_string()
}

#[cfg(test)]
mod tests;
