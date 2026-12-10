//! Reshapes `external_auth_providers` for Forge's external sign-in (AsterForge#230): the provider
//! row now says what `aster_forge_auth::external::sign_in::ProviderPolicy` reads, and its client
//! secret is stored sealed.
//!
//! - `auto_provision_enabled` becomes `account_creation` (Forge's `AccountCreation`): `true` →
//!   `immediate`, `false` → `after_mail_confirmation`.
//! - `auto_link_verified_email_enabled` is dropped: no address ever links an identity; its owner
//!   signs in and links.
//! - `require_email_verified` is dropped: whether a provider vouches for an address is Forge's
//!   judgement (the verified claim, the authoritative domains, the provider kind).
//! - `authoritative_domains` (the address domains the provider is authoritative for, stored as
//!   `allowed_domains` is) and `trusted_tenant` (a Microsoft Entra tenant ID) are added, empty:
//!   no release stored either. The tenant a Microsoft provider is configured with (`options`)
//!   stays as it is; it is not a trusted tenant.
//! - `client_secret` (plaintext) goes: a non-empty secret moves to
//!   `external_auth_client_secrets_to_seal`, where it awaits its seal by
//!   [`crate::provider_secrets::seal_staged_client_secrets`], the second step of the same
//!   [`crate::Migrator::run`], which has the master key; `sealed_client_secret` takes the
//!   envelope. An empty secret was "not configured"
//!   and stays so.
//! - On MySQL the provider's key columns (`provider_kind`, `key`: the unique index the routes
//!   look providers up by) compare byte for byte (`utf8mb4_0900_bin`), as on the other backends.
//!   Values unique under the old case-insensitive collation stay unique.
//!
//! Every step is judged from the catalog, so a rerun after a crash between statements (MySQL
//! commits each DDL statement) continues where it stopped. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the adoption of Forge's external sign-in; remove when the history is
//! squashed into a baseline that starts after the adoption (0.1.0).

use aster_forge_db::ExecuteSql as _;
use aster_forge_db_migration::ByteExactColumns;
use sea_orm_migration::prelude::*;

use crate::provider_secrets::{PROVIDERS, SEALED_CLIENT_SECRET, STAGED};

/// The legacy plaintext secret column.
const CLIENT_SECRET: &str = "client_secret";
/// The legacy account creation switch.
const AUTO_PROVISION: &str = "auto_provision_enabled";
/// The columns dropped without a successor.
const DROPPED: [&str; 2] = ["auto_link_verified_email_enabled", "require_email_verified"];

/// The new account creation column and its stored values.
const ACCOUNT_CREATION: &str = "account_creation";
const IMMEDIATE: &str = "immediate";
const AFTER_MAIL_CONFIRMATION: &str = "after_mail_confirmation";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        account_creation(manager).await?;
        for column in DROPPED {
            drop_column(manager, column).await?;
        }
        for column in [
            ColumnDef::new(Alias::new("authoritative_domains"))
                .text()
                .null()
                .to_owned(),
            ColumnDef::new(Alias::new("trusted_tenant"))
                .string_len(36)
                .null()
                .to_owned(),
            ColumnDef::new(Alias::new(SEALED_CLIENT_SECRET))
                .text()
                .null()
                .to_owned(),
        ] {
            add_column(manager, column).await?;
        }
        stage_client_secrets(manager).await?;
        ByteExactColumns::new()
            .table(PROVIDERS, &["provider_kind", "key"])
            .prepare(manager)
            .await?
            .apply(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the external sign-in provider reshape is irreversible; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}

/// `account_creation` from `auto_provision_enabled`, then the old column dropped.
async fn account_creation(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    add_column(
        manager,
        ColumnDef::new(Alias::new(ACCOUNT_CREATION))
            .string_len(32)
            .not_null()
            .default(AFTER_MAIL_CONFIRMATION)
            .to_owned(),
    )
    .await?;
    if manager.has_column(PROVIDERS, AUTO_PROVISION).await? {
        manager
            .get_connection()
            .execute_sql(&format!(
                "UPDATE {PROVIDERS} SET {ACCOUNT_CREATION} = CASE WHEN {AUTO_PROVISION} \
                 THEN '{IMMEDIATE}' ELSE '{AFTER_MAIL_CONFIRMATION}' END"
            ))
            .await?;
    }
    drop_column(manager, AUTO_PROVISION).await
}

/// Every non-empty plaintext secret moved to the staging table, then the plaintext column
/// dropped.
async fn stage_client_secrets(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if !manager.has_column(PROVIDERS, CLIENT_SECRET).await? {
        return Ok(());
    }
    manager
        .create_table(
            Table::create()
                .table(Alias::new(STAGED))
                .if_not_exists()
                .col(
                    ColumnDef::new(Alias::new("provider_id"))
                        .big_integer()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(Alias::new(CLIENT_SECRET)).text().not_null())
                .to_owned(),
        )
        .await?;
    manager
        .get_connection()
        .execute_sql(&format!(
            "INSERT INTO {STAGED} (provider_id, {CLIENT_SECRET}) \
             SELECT p.id, p.{CLIENT_SECRET} FROM {PROVIDERS} p \
             WHERE p.{CLIENT_SECRET} IS NOT NULL AND p.{CLIENT_SECRET} <> '' \
             AND NOT EXISTS (SELECT 1 FROM {STAGED} s WHERE s.provider_id = p.id)"
        ))
        .await?;
    drop_column(manager, CLIENT_SECRET).await
}

async fn add_column(manager: &SchemaManager<'_>, column: ColumnDef) -> Result<(), DbErr> {
    if manager
        .has_column(PROVIDERS, &column.get_column_name())
        .await?
    {
        return Ok(());
    }
    manager
        .alter_table(
            Table::alter()
                .table(Alias::new(PROVIDERS))
                .add_column(column)
                .to_owned(),
        )
        .await
}

async fn drop_column(manager: &SchemaManager<'_>, column: &str) -> Result<(), DbErr> {
    if !manager.has_column(PROVIDERS, column).await? {
        return Ok(());
    }
    manager
        .alter_table(
            Table::alter()
                .table(Alias::new(PROVIDERS))
                .drop_column(Alias::new(column))
                .to_owned(),
        )
        .await
}
