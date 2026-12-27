//! The launcher `clientToken` joins the sealed secrets (review finding M1, #244): a database
//! backup, read-only injection or debug dump must not expose the one secret launchers still
//! hold, and the authlib-injector protocol needs the original value back (a `refresh` echoes
//! it, and it may be omitted there), so it is sealed, not hashed, like the other product
//! secrets ([`crate::secrets`]).
//!
//! A migration has no master key, so this one stages every stored plaintext token
//! ([`crate::secrets::stage`], bound to its extras row's `session_id`) and empties the column;
//! the second step of the same [`crate::Migrator::run`] seals the staged tokens back into their
//! rows. The column is empty only between those two steps, and nothing reads it there: no
//! process gets past `Migrator::run` while a secret is staged. A stored token is never empty or
//! blank (`authenticate` generates one when the request omits it), so an empty column means
//! "awaiting its seal", not "unset".
//!
//! The column widens from `short_text(.., 255)` to [`ddl::large_text`]: an envelope carries a
//! nonce, an authentication tag and base64 expansion (a 255-character token seals to about 384
//! characters). SQLite declares but never enforces a length, so there is nothing to alter.
//!
//! Each step is repeatable, so a rerun after a crash between them (MySQL commits each
//! statement) continues: staging skips a session already staged, and emptying an empty column
//! changes nothing. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the beta.3 → sealed clientToken upgrade; remove with the migration when
//! the history is squashed into a baseline that starts at or after the sealed client-token
//! shape (v0.1.0).

use aster_forge_db_migration::ddl;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, StatementBuilder};

use crate::secrets::{CLIENT_TOKEN, SealedSecretSubject, YGGDRASIL_SESSION_EXTRAS, stage};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        widen_column(manager).await?;
        stage_plaintext_tokens(manager).await?;
        empty_column(manager).await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "sealing the launcher client tokens is irreversible; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}

/// Widens the column to the envelope's size class: `large_text` on PostgreSQL and MySQL
/// (repeating it changes nothing), nothing on SQLite (a declared length is not enforced there).
async fn widen_column(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if manager.get_database_backend() == DatabaseBackend::Sqlite {
        return Ok(());
    }
    manager
        .alter_table(
            Table::alter()
                .table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
                .modify_column(
                    ddl::large_text(manager.get_database_backend(), Alias::new(CLIENT_TOKEN))
                        .not_null(),
                )
                .to_owned(),
        )
        .await
}

/// Every stored plaintext token staged for its seal ([`crate::secrets::stage`]).
async fn stage_plaintext_tokens(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let db = manager.get_connection();
    let select = Query::select()
        .columns([Alias::new("session_id"), Alias::new(CLIENT_TOKEN)])
        .from(Alias::new(YGGDRASIL_SESSION_EXTRAS))
        .and_where(Expr::col(Alias::new(CLIENT_TOKEN)).ne(""))
        .order_by(Alias::new("session_id"), Order::Asc)
        .to_owned();
    let secrets = db
        .query_all_raw(StatementBuilder::build(&select, &db.get_database_backend()))
        .await?
        .into_iter()
        .map(|row| {
            Ok((
                SealedSecretSubject::ClientToken {
                    session_id: row.try_get_by_index(0)?,
                },
                row.try_get_by_index(1)?,
            ))
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    stage(manager, &secrets).await
}

/// The plaintext goes: the column stays `NOT NULL`, so the staged tokens' rows hold the empty
/// string until the run's second step seals them.
async fn empty_column(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    #[expect(
        clippy::disallowed_methods,
        reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
    )]
    let empty = Query::update()
        .table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
        .value(Alias::new(CLIENT_TOKEN), "")
        .and_where(Expr::col(Alias::new(CLIENT_TOKEN)).ne(""))
        .to_owned();
    manager.get_connection().execute(&empty).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
