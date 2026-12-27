//! The SMTP password and the Yggdrasil signing key become sealed settings (Forge's
//! `SealedSecret`): their stored value is an envelope sealed with `secrets.master_key`, or empty
//! for "not set".
//!
//! A migration has no master key, so this one stages each set value ([`crate::secrets::stage`])
//! and empties the stored value; the second step of the same [`crate::Migrator::run`] seals the
//! staged values into their rows. A value that is empty or blank was "not configured" (the
//! signing key's type and the SMTP readiness rule both read a blank value as unset) and is stored
//! empty, unsealed.
//!
//! Each statement is repeatable, so a rerun after a crash between them (MySQL commits each one)
//! continues: staging skips a subject already staged, and emptying an empty value changes
//! nothing. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the adoption of Forge's sealed settings; remove when the history is
//! squashed into a baseline that starts after the adoption (0.1.0).

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::StatementBuilder;

use crate::secrets::{
    SETTING_KEY, SETTING_VALUE, SETTINGS, SealedSecretSubject, SealedSetting, stage,
};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        let keys = SealedSetting::ALL.map(SealedSetting::key);
        let select = Query::select()
            .columns([Alias::new(SETTING_KEY), Alias::new(SETTING_VALUE)])
            .from(Alias::new(SETTINGS))
            .and_where(Expr::col(Alias::new(SETTING_KEY)).is_in(keys))
            .and_where(Expr::col(Alias::new(SETTING_VALUE)).ne(""))
            .to_owned();
        let mut secrets = Vec::new();
        for row in db
            .query_all_raw(StatementBuilder::build(&select, &db.get_database_backend()))
            .await?
        {
            let key: String = row.try_get_by_index(0)?;
            let value: String = row.try_get_by_index(1)?;
            let Some(setting) = SealedSetting::ALL
                .into_iter()
                .find(|setting| setting.key() == key)
            else {
                continue;
            };
            if !value.trim().is_empty() {
                secrets.push((SealedSecretSubject::Setting(setting), value));
            }
        }
        stage(manager, &secrets).await?;
        #[expect(
            clippy::disallowed_methods,
            reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
        )]
        let empty = Query::update()
            .table(Alias::new(SETTINGS))
            .value(Alias::new(SETTING_VALUE), "")
            .and_where(Expr::col(Alias::new(SETTING_KEY)).is_in(keys))
            .and_where(Expr::col(Alias::new(SETTING_VALUE)).ne(""))
            .to_owned();
        db.execute(&empty).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "sealing the SMTP password and the signing key is irreversible; restore a \
             pre-upgrade backup"
                .to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests;
