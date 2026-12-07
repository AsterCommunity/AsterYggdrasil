//! Binds external-auth email verification flows to the browser that started them.
//!
//! Adds the nullable `browser_binding_hash` column. Flows created before this migration keep
//! `NULL` and are refused by every recovery step (start, confirm, password link), so an
//! in-flight recovery from before the upgrade must be started again with a fresh external
//! sign-in. Nothing is backfilled: a binding cannot be invented for a browser that never got one.
//!
//! Also indexes the columns the per-address and per-identity mail cooldowns query.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const TABLE: &str = "external_auth_email_verification_flows";
const BINDING_COLUMN: &str = "browser_binding_hash";
const TARGET_INDEX: &str = "idx_external_auth_email_flows_target_requested";
const IDENTITY_INDEX: &str = "idx_external_auth_email_flows_provider_subject";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // MySQL commits each DDL statement on its own, so a failed run may resume with some
        // of these already present; every step checks before it changes anything.
        if !manager.has_column(TABLE, BINDING_COLUMN).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(ExternalAuthEmailVerificationFlows::Table)
                        .add_column(
                            ColumnDef::new(ExternalAuthEmailVerificationFlows::BrowserBindingHash)
                                .string_len(64)
                                .null(),
                        )
                        .to_owned(),
                )
                .await?;
        }
        if !manager.has_index(TABLE, TARGET_INDEX).await? {
            manager
                .create_index(
                    Index::create()
                        .name(TARGET_INDEX)
                        .table(ExternalAuthEmailVerificationFlows::Table)
                        .col(ExternalAuthEmailVerificationFlows::TargetEmail)
                        .col(ExternalAuthEmailVerificationFlows::EmailRequestedAt)
                        .to_owned(),
                )
                .await?;
        }
        if !manager.has_index(TABLE, IDENTITY_INDEX).await? {
            manager
                .create_index(
                    Index::create()
                        .name(IDENTITY_INDEX)
                        .table(ExternalAuthEmailVerificationFlows::Table)
                        .col(ExternalAuthEmailVerificationFlows::ProviderId)
                        .col(ExternalAuthEmailVerificationFlows::Subject)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in [IDENTITY_INDEX, TARGET_INDEX] {
            if manager.has_index(TABLE, name).await? {
                manager
                    .drop_index(
                        Index::drop()
                            .name(name)
                            .table(ExternalAuthEmailVerificationFlows::Table)
                            .to_owned(),
                    )
                    .await?;
            }
        }
        if manager.has_column(TABLE, BINDING_COLUMN).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(ExternalAuthEmailVerificationFlows::Table)
                        .drop_column(ExternalAuthEmailVerificationFlows::BrowserBindingHash)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum ExternalAuthEmailVerificationFlows {
    Table,
    ProviderId,
    Subject,
    TargetEmail,
    EmailRequestedAt,
    BrowserBindingHash,
}
