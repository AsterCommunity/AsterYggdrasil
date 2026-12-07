//! Stored usernames and email addresses take the canonical form Forge's parsers produce.
//!
//! Forge's `Username` and `NormalizedEmail` each hold one value, which the product stores, looks
//! accounts up by, keeps unique and keys the login failure backoff on; the credential verifier
//! compares the stored value byte for byte with that canonical key. `CanonicalColumns` rewrites
//! the columns `crate::canonical_logins` declares to that form and, on `MySQL`, makes them
//! byte-exact (`utf8mb4_0900_bin`). It runs after `m20261209_000001_confirmed_email_ownership`
//! has dropped the unique index on `users.pending_email`. `m20261128_000001_require_canonical_logins`
//! already refused the upgrade, before any of its DDL, for every value without a canonical form
//! and every collision; this run checks again under its locks. Irreversible: the original
//! spelling is not kept.

use sea_orm_migration::prelude::*;

use crate::canonical_logins;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        canonical_logins::columns()
            .run(manager)
            .await
            .map_err(canonical_logins::migration_error)?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "canonical usernames and email addresses cannot be restored to their original \
             spelling"
                .to_owned(),
        ))
    }
}
