//! Make the product's identifier columns compare byte for byte on MySQL, as
//! SQLite and PostgreSQL already compare them (#173).
//!
//! MySQL's default collation `utf8mb4_0900_ai_ci` ignores case and accents,
//! so a unique index refused two hashes or tokens that differ only in case,
//! and a lookup matched another case of the value, only on MySQL. Forge's
//! `ByteExactColumns` moves each listed column to `utf8mb4_0900_bin`, keeping
//! its length, nullability, default and indexes; columns already byte-exact
//! are skipped, so a rerun after an interrupted upgrade completes it.
//!
//! Listed: every string column of a unique or primary key, and the columns
//! looked up by exact value without one, of the tables this product keeps.
//! Not listed here:
//! - Minecraft profile names stay case-insensitive (#174).
//! - Usernames and emails are made canonical and byte-exact with the account
//!   import.
//! - Tables Forge takes over (sessions, passkeys, contact tokens, external
//!   auth identities and flows, system config, runtime leases, scheduled tasks,
//!   mail outbox, audit) are imported into Forge's byte-exact tables and
//!   dropped; background tasks are imported by
//!   `m20261210_000007_import_background_tasks`.
//! - `yggdrasil_tokens` is dropped without an import: launcher tokens are
//!   Forge bearer sessions (`m20261211_000005_session_extras`).
//! - `user_invitations` is dropped without an import: invitations are Forge's
//!   (`m20261211_000003_discard_short_lived_auth_state`).
//! - The external sign-in providers' keys are made byte-exact with the
//!   providers' reshape (`m20261211_000007`).
//!
//! `MySQL`'s DDL is not transactional: each table is altered on its own.

use aster_forge_db_migration::ByteExactColumns;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The columns made byte-exact, by table.
pub(crate) fn byte_exact_columns() -> ByteExactColumns {
    ByteExactColumns::new()
        .table("minecraft_profiles", &["uuid"])
        .table("minecraft_profile_textures", &["texture_type"])
        .table(
            "minecraft_texture_blobs",
            &["hash", "active_hash", "storage_key"],
        )
        .table("minecraft_texture_tags", &["normalized_name"])
        .table("user_operator_scopes", &["scope"])
        .table("wardrobe_items", &["fingerprint"])
        .table("yggdrasil_session_forward_servers", &["base_url"])
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        byte_exact_columns()
            .prepare(manager)
            .await?
            .apply(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Going back to a case-insensitive collation could fail on values
        // that now differ only in case; the change is one-way.
        Err(DbErr::Migration(
            "byte-exact identifier columns cannot be reverted".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests;
