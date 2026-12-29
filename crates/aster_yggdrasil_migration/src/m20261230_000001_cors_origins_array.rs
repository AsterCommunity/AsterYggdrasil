//! Converts the stored `cors_allowed_origins` value from the legacy comma-separated text to the
//! JSON array its setting now parses (`StringArray`).
//!
//! `cors_allowed_origins` is now a JSON array of origin strings. An installation upgraded from a
//! release that stored a comma-separated list would otherwise fail startup when the stored value
//! is checked against the new setting type. Empty text becomes `[]`; an already stored JSON array
//! is left untouched. Irreversible: `down` refuses.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

const TABLE: &str = "aster_forge_system_config";
const KEY: &str = "key";
const VALUE: &str = "value";
const SETTING_KEY: &str = "cors_allowed_origins";
const VALUE_TYPE_COLUMN: &str = "value_type";
const VALUE_TYPE: &str = "string_array";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        let select = Query::select()
            .column(Alias::new(VALUE))
            .from(Alias::new(TABLE))
            .and_where(Expr::col(Alias::new(KEY)).eq(SETTING_KEY))
            .to_owned();
        let Some(row) = db.query_one(&select).await? else {
            return Ok(());
        };
        let old: String = row.try_get_by_index(0)?;
        let new = cors_origins_json_array(&old)?;
        if new == old {
            return Ok(());
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
        )]
        let update = Query::update()
            .table(Alias::new(TABLE))
            .value(Alias::new(VALUE), new)
            .value(Alias::new(VALUE_TYPE_COLUMN), VALUE_TYPE)
            .and_where(Expr::col(Alias::new(KEY)).eq(SETTING_KEY))
            .to_owned();
        db.execute(&update).await?;
        tracing::info!(
            key = SETTING_KEY,
            "converted stored CORS origins to a JSON array"
        );
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "converting stored CORS origins to a JSON array is irreversible; restore a \
             pre-upgrade backup"
                .to_owned(),
        ))
    }
}

/// The JSON array form of a stored `cors_allowed_origins` value: a legacy comma-separated list
/// becomes a JSON array of the trimmed non-empty entries, and an existing JSON array is kept.
fn cors_origins_json_array(stored: &str) -> Result<String, DbErr> {
    let trimmed = stored.trim();
    if trimmed.starts_with('[') {
        return Ok(stored.to_owned());
    }
    if trimmed.is_empty() {
        return Ok("[]".to_owned());
    }
    let origins: Vec<&str> = trimmed
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .collect();
    serde_json::to_string(&origins)
        .map_err(|_| DbErr::Migration("failed to encode CORS origins as JSON".to_owned()))
}

#[cfg(test)]
mod tests;
