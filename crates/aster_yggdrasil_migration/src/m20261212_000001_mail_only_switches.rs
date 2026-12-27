//! Turns off the stored mail-only switches while mail delivery is not configured.
//!
//! `auth_register_activation_enabled` and `auth_email_code_login_enabled` only work through mail.
//! From this release a config write refuses either on while mail delivery is not configured
//! (an SMTP host and a from address, Forge's `MailRuntimeSettings::is_configured`), and startup
//! checks every stored value as a write would. Such a combination can only come from before the
//! upgrade, where it never worked: activation mails were never delivered and new accounts stayed
//! awaiting activation. This migration switches each such stored switch off once, with a WARN
//! line naming it; accounts already awaiting activation are recovered with the administrator's
//! "activate" action. Anything else is left as it is.
//!
//! Irreversible: `down` refuses (the previous value never worked).

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, StatementBuilder};

/// Forge's system settings table and its columns.
const TABLE: &str = "aster_forge_system_config";
const KEY: &str = "key";
const VALUE: &str = "value";

/// The SMTP settings whose stored values decide whether mail delivery is configured: both must
/// be non-blank. Absent rows hold their defaults, which are empty.
pub(crate) const MAIL_DELIVERY_KEYS: [&str; 2] = ["mail_smtp_host", "mail_from_address"];

/// The switches whose flows only work through mail.
pub(crate) const MAIL_ONLY_SWITCHES: [&str; 2] = [
    "auth_register_activation_enabled",
    "auth_email_code_login_enabled",
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        let stored = stored_values(db, &MAIL_DELIVERY_KEYS).await?;
        let configured = MAIL_DELIVERY_KEYS.iter().all(|key| {
            stored
                .iter()
                .any(|(stored_key, value)| stored_key == key && !value.trim().is_empty())
        });
        if configured {
            return Ok(());
        }
        for (key, value) in stored_values(db, &MAIL_ONLY_SWITCHES).await? {
            if value.trim() != "true" {
                continue;
            }
            #[expect(
                clippy::disallowed_methods,
                reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
            )]
            let update = Query::update()
                .table(Alias::new(TABLE))
                .value(Alias::new(VALUE), "false")
                .and_where(Expr::col(Alias::new(KEY)).eq(key.as_str()))
                .to_owned();
            db.execute(&update).await?;
            tracing::warn!(
                setting = key.as_str(),
                "upgrade: turned the setting off because mail delivery is not configured; \
                 it only works through mail. Configure mail delivery before turning it on again, \
                 and activate accounts awaiting activation from the admin user page"
            );
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "turning off the mail-only switches is irreversible; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}

/// The stored `(key, value)` rows of `keys`.
async fn stored_values<C: ConnectionTrait>(
    db: &C,
    keys: &[&str],
) -> Result<Vec<(String, String)>, DbErr> {
    let select = Query::select()
        .columns([Alias::new(KEY), Alias::new(VALUE)])
        .from(Alias::new(TABLE))
        .and_where(Expr::col(Alias::new(KEY)).is_in(keys.iter().copied()))
        .to_owned();
    let statement = StatementBuilder::build(&select, &db.get_database_backend());
    db.query_all_raw(statement)
        .await?
        .into_iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect()
}

#[cfg(test)]
mod tests;
