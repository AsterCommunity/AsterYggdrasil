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
//! - `mail_outbox_retention_days` is new: master never deleted outbox rows, so an existing
//!   installation (its imported settings are in the table) that does not store the key gets `0`,
//!   keep forever. A fresh installation's table is empty here (startup's `ensure_defaults` seeds
//!   the defaults later), so it keeps the 30-day default; a stored value is kept.
//!
//! Every changed value is logged at INFO with its key, old and new value. These settings hold no
//! secret.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

const TABLE: &str = "aster_forge_system_config";
const AUDIT_RETENTION_KEY: &str = "audit_log_retention_days";
const INTERVAL_KEY: &str = "maintenance_cleanup_interval_secs";
const MAIL_RETENTION_KEY: &str = "mail_outbox_retention_days";
/// How much of an old value the INFO line shows: a stored value can be any text.
const OLD_VALUE_LOG_CHARS: usize = 64;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        keep_outbox_rows_of_existing_installations(db).await?;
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
            // A migration step has no process clock: it reads the system clock through Forge's Clock.
            let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
                aster_forge_utils::time::SystemClock,
            ))
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .map_err(|problem| DbErr::Custom(problem.to_string()))?;
            #[expect(
                clippy::disallowed_methods,
                reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
            )]
            let update = Query::update()
                .table(Alias::new(TABLE))
                .value(Alias::new("value"), new.clone())
                .value(Alias::new("updated_at"), now)
                .and_where(Expr::col(Alias::new("key")).eq(key))
                .to_owned();
            db.execute(&update).await?;
            tracing::info!(
                key,
                old = %old.chars().take(OLD_VALUE_LOG_CHARS).collect::<String>(),
                new = %new,
                "repaired a stored maintenance setting"
            );
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the maintenance settings repair is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}

/// Stores `0` (keep forever) for `mail_outbox_retention_days` on an installation that has
/// settings but not this key; a fresh installation and a stored value are left alone.
async fn keep_outbox_rows_of_existing_installations(
    db: &impl ConnectionTrait,
) -> Result<(), DbErr> {
    let stored = |key: Option<&str>| {
        let mut select = Query::select()
            .expr(Expr::col(Alias::new("id")).count())
            .from(Alias::new(TABLE))
            .to_owned();
        if let Some(key) = key {
            select.and_where(Expr::col(Alias::new("key")).eq(key));
        }
        select
    };
    let count = |row: Option<sea_orm_migration::sea_orm::QueryResult>| -> Result<i64, DbErr> {
        row.map_or(Ok(0), |row| row.try_get_by_index(0))
    };
    let settings = count(db.query_one(&stored(None)).await?)?;
    let present = count(db.query_one(&stored(Some(MAIL_RETENTION_KEY))).await?)?;
    if settings == 0 || present > 0 {
        return Ok(());
    }
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(
        aster_forge_utils::time::SystemClock,
    ))
    .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
    .map_err(|problem| DbErr::Custom(problem.to_string()))?;
    let insert = Query::insert()
        .into_table(Alias::new(TABLE))
        .columns([
            Alias::new("key"),
            Alias::new("value"),
            Alias::new("value_type"),
            Alias::new("category"),
            Alias::new("description"),
            Alias::new("updated_at"),
        ])
        .values_panic([
            MAIL_RETENTION_KEY.into(),
            "0".into(),
            "number".into(),
            // Startup's `ensure_defaults` writes the registry's category and description.
            "".into(),
            "".into(),
            now.into(),
        ])
        .to_owned();
    db.execute(&insert).await?;
    tracing::info!(
        key = MAIL_RETENTION_KEY,
        new = "0",
        "kept the mail outbox rows of an existing installation"
    );
    Ok(())
}

/// Master read the audit retention as an `i64` and ran 90 days unless it was positive.
fn audit_retention(value: &str) -> String {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|days| *days > 0)
        .map_or(90, |days| Ord::min(days, 36_500))
        .to_string()
}

/// Master read the interval as a `u64` and ran 3600 seconds unless it was positive.
fn maintenance_interval(value: &str) -> String {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|secs| *secs > 0)
        .map_or(3600, |secs| Ord::clamp(secs, 60, 86_400))
        .to_string()
}

#[cfg(test)]
mod tests;
