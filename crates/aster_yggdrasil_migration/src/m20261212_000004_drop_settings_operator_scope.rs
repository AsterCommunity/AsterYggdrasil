//! Removes the settings operator scope: operators no longer receive the settings scope. The
//! settings (the mail server, the public site URL, the mail templates) and the session forward
//! servers are for administrators only, so the scope no longer exists and the operators holding it
//! lose it; their other scopes stay. Idempotent; irreversible (`down` refuses).
//!
//! TODO(1.0): remove when the history is squashed into a baseline that starts after 0.1.0.

use aster_forge_db::ExecuteSql as _;
use sea_orm_migration::prelude::*;

/// The removed scope, as `m20261126_000001_namespace_permission_ids` stored it.
const SETTINGS_SCOPE: &str = "com.astercosm.yggdrasil.permission.admin.settings";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_sql(&format!(
                "DELETE FROM user_operator_scopes WHERE scope = '{SETTINGS_SCOPE}'"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "removing the settings operator scope is irreversible; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}
