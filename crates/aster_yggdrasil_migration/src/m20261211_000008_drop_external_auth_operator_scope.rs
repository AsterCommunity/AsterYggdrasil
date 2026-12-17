//! Removes the external sign-in operator scope: managing providers is for administrators only
//! (their client secrets and the account creation they govern), so the scope no longer exists and
//! the operators holding it lose it. Idempotent; irreversible (`down` refuses).
//!
//! TODO(1.0): part of the adoption of Forge's external sign-in; remove when the history is
//! squashed into a baseline that starts after the adoption (0.1.0).

use aster_forge_db::ExecuteSql as _;
use sea_orm_migration::prelude::*;

/// The removed scope, as `m20261126_000001_namespace_permission_ids` stored it.
const EXTERNAL_AUTH_SCOPE: &str = "com.astercosm.yggdrasil.permission.admin.external_auth";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_sql(&format!(
                "DELETE FROM user_operator_scopes WHERE scope = '{EXTERNAL_AUTH_SCOPE}'"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "removing the external sign-in operator scope is irreversible; restore a pre-upgrade \
             backup"
                .to_owned(),
        ))
    }
}
