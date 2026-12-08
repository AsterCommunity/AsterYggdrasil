//! Refuses the upgrade, changing nothing, while a stored username or email address has no
//! canonical form or two accounts would share one.
//!
//! `m20261209_000002_canonical_logins` rewrites these values, and it must run after
//! `m20261209_000001_confirmed_email_ownership` drops the unique index on `users.pending_email`.
//! Every migration of this release from `m20261129_000001_texture_assets_and_blobs` on changes
//! the schema, and on `MySQL` that DDL is not transactional. This preflight checks the same
//! declaration (`crate::canonical_logins`) first, with `CanonicalColumns::check`: no DDL, no
//! writes. On `SQLite` and `PostgreSQL` the refused run is rolled back as a whole. On `MySQL`,
//! Forge's own tables, which migrate first, stay applied, and so do earlier product migrations
//! when the upgrade starts before v0.1.0-beta.2. `down` is a no-op.
//!
//! Its version is dated before its siblings on purpose: it must sort after the last migration
//! of v0.1.0-beta.2 (`m20261126_000001`) and before the first schema change of this release
//! (`m20261129_000001`). Do not move it next to the migration that rewrites the values.

use sea_orm_migration::prelude::*;

use crate::canonical_logins;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        canonical_logins::columns()
            .check(manager)
            .await
            .map_err(canonical_logins::migration_error)
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
