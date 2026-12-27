//! Removes the administrator-only operator scopes: the external sign-in scope and the settings
//! scope. Managing external sign-in providers, settings and the session forward servers is for
//! administrators only (the provider client secrets and the account creation they govern
//! included), so the scopes no longer exist and the operators holding them lose them while their
//! other scopes stay. Idempotent; irreversible (`down` refuses).
//!
//! TODO(1.0): part of the adoption of Forge's external sign-in; remove when the history is
//! squashed into a baseline that starts after the adoption (0.1.0).

use sea_orm_migration::prelude::*;

/// The removed scopes, as `m20261126_000001_namespace_permission_ids` stored them.
const REMOVED_SCOPES: [&str; 2] = [
    "com.astercosm.yggdrasil.permission.admin.external_auth",
    "com.astercosm.yggdrasil.permission.admin.settings",
];

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        #[expect(
            clippy::disallowed_methods,
            reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
        )]
        manager
            .execute(
                Query::delete()
                    .from_table(UserOperatorScopes::Table)
                    .and_where(Expr::col(UserOperatorScopes::Scope).is_in(REMOVED_SCOPES))
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "removing the external sign-in and settings operator scopes is irreversible; restore \
             a pre-upgrade backup"
                .to_owned(),
        ))
    }
}

#[derive(DeriveIden)]
enum UserOperatorScopes {
    Table,
    Scope,
}
