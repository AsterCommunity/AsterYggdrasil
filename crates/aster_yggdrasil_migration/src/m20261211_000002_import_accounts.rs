//! Copies the legacy `users` into Forge's account table (`aster_forge_auth_accounts`) with
//! `aster_forge_auth::accounts::import::AccountImport`, ids kept.
//!
//! What each account becomes (Forge's rules, configured in [`crate::legacy_users`]):
//!
//! - id copied; new accounts continue after the legacy table's id high-water mark;
//! - public id copied from `public_uuid` (a version 4 UUID in 32 lowercase hex digits, as this
//!   product generates them); the tokens' `sub` from now on;
//! - username (lowercased by the previous migration) and address parsed and stored canonical;
//! - `password_hash`, `status`, `must_change_password`, `created_at`, `updated_at` copied;
//! - `email_verified_at` set: the address is `Assumed`; `NULL`: `AwaitingActivation` with the
//!   hash kept, or `Unchecked` without a hash when an external identity is linked;
//! - `session_version` moved on by one, so every session and token issued before the upgrade
//!   ends;
//! - `pending_email` cleared: an email change in progress at the upgrade is asked for again (its
//!   confirmation token is discarded by `m20261211_000003`).
//!
//! Everything is checked before anything changes. A value Forge cannot take (an unparsable name
//! or address, an address another account holds, a public id that is not a canonical UUID v4, an
//! unknown status, a session version out of range) refuses the upgrade with every refused value
//! and a proposed fix, listed in the startup error's operator detail; nothing changes and the
//! previous release still starts. While the legacy table keeps `password_hash` a rerun copies it
//! again, so a crash before the reshape continues cleanly. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the adoption of Forge's account table; remove when the history is squashed
//! into a baseline that starts after the adoption (0.1.0).

use sea_orm_migration::prelude::*;

use crate::legacy_users;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        legacy_users::import().run(manager).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the account import is irreversible; restore a pre-upgrade backup".to_owned(),
        ))
    }
}
