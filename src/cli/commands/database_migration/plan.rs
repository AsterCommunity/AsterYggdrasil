//! Product-owned table selection and dependency-ordered migration plans.

use crate::cli::common::database::{quote_ident, scalar_i64, source_table_names};
use std::collections::BTreeSet;

use crate::errors::{AsterError, Result};
use sea_orm::{ConnectionTrait, DatabaseConnection};

use super::{
    helpers::count_rows,
    model::{TablePlan, TableReport},
    schema::load_table_plan,
};

pub(super) const COPY_TABLE_ORDER: &[&str] = &[
    "users",
    "user_profiles",
    "auth_sessions",
    "contact_verification_tokens",
    "user_invitations",
    "external_auth_providers",
    "external_auth_identities",
    "external_auth_login_flows",
    "external_auth_email_verification_flows",
    "passkeys",
    "user_operator_scopes",
    "user_bans",
    "user_ban_events",
    "minecraft_profiles",
    "yggdrasil_tokens",
    "minecraft_texture_blobs",
    "minecraft_textures",
    "wardrobe_items",
    "texture_library_rounds",
    "minecraft_texture_tags",
    "minecraft_profile_textures",
    "minecraft_texture_tag_bindings",
    "minecraft_texture_reports",
    "yggdrasil_session_forward_servers",
    "system_config",
    "audit_logs",
    "mail_outbox",
    "background_tasks",
    "runtime_leases",
    "scheduled_tasks",
    // Forge-owned tables, created by the Forge migrations the target runs
    // (`aster_yggdrasil_migration::forge_migrations`). A source table missing
    // from this list is refused as unsupported, so a Forge release that adds
    // one cannot be copied silently without it.
    "aster_forge_runtime_leases",
    "aster_forge_scheduled_tasks",
    "aster_forge_system_config",
    "aster_forge_mail_outbox",
    "aster_forge_audit_logs",
];

pub(super) const MIGRATION_TABLE: &str = "seaql_migrations";
pub(super) const CHECKPOINT_TABLE: &str = "aster_cli_database_migrations";
pub(super) const DEFAULT_COPY_BATCH_SIZE: i64 = 200;
pub(super) const PROGRESS_ENV: &str = "ASTER_CLI_PROGRESS";
pub(super) const COPY_BATCH_SIZE_ENV: &str = "ASTER_CLI_COPY_BATCH_SIZE";
pub(super) const FAIL_AFTER_BATCHES_ENV: &str = "ASTER_CLI_FAIL_AFTER_BATCHES";

pub(super) async fn load_source_plans(source: &DatabaseConnection) -> Result<Vec<TablePlan>> {
    let backend = source.get_database_backend();
    let existing_tables = source_table_names(source, backend).await?;
    validate_source_tables(&existing_tables)?;
    let existing = existing_tables
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let mut plans = Vec::with_capacity(COPY_TABLE_ORDER.len());
    for table in COPY_TABLE_ORDER {
        if !existing.contains(table) {
            return Err(AsterError::validation_error(format!(
                "source database is missing expected table '{table}'"
            )));
        }
        let plan = load_table_plan(source, backend, table).await?;
        if plan.primary_key.is_empty() {
            return Err(AsterError::validation_error(format!(
                "source table '{table}' has no primary key; resumable copy requires a stable unique order"
            )));
        }
        let null_key = plan
            .primary_key
            .iter()
            .map(|column| format!("{} IS NULL", quote_ident(backend, column)))
            .collect::<Vec<_>>()
            .join(" OR ");
        if scalar_i64(
            source,
            backend,
            &format!(
                "SELECT COUNT(*) FROM {} WHERE {null_key}",
                quote_ident(backend, table)
            ),
        )
        .await?
            > 0
        {
            return Err(AsterError::validation_error(format!(
                "source table '{table}' has NULL primary key values; resumable copy requires a stable unique order"
            )));
        }
        for column in &plan.columns {
            let kind = column.raw_type.to_ascii_lowercase();
            if kind == "numeric" || kind.starts_with("decimal") || kind.starts_with("numeric(") {
                return Err(AsterError::validation_error(
                    "exact-decimal columns are unsupported by this migration; refusing a potentially lossy conversion",
                ));
            }
        }
        plans.push(plan);
    }
    Ok(plans)
}

fn validate_source_tables(existing_tables: &[String]) -> Result<()> {
    let known = COPY_TABLE_ORDER
        .iter()
        .copied()
        // Migration histories and schema backfill markers are written by the
        // target's own migration run, not product data to copy over them.
        .chain([
            MIGRATION_TABLE,
            aster_forge_db_migration::FORGE_MIGRATION_TABLE,
            CHECKPOINT_TABLE,
            "m20261129_stage",
        ])
        .collect::<BTreeSet<_>>();
    let unknown = existing_tables
        .iter()
        .filter(|table| !known.contains(table.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(AsterError::validation_error(format!(
        "source database contains unsupported tables that would not be migrated: {}",
        unknown.join(", ")
    )))
}

pub(super) fn plans_to_reports(plans: &[TablePlan]) -> Vec<TableReport> {
    plans
        .iter()
        .map(|plan| TableReport {
            name: plan.name.clone(),
            primary_key: plan.primary_key.clone(),
            source_rows: plan.source_rows,
            target_rows: 0,
            copied_rows: 0,
            sequence_reset: plan.sequence_reset,
        })
        .collect()
}

pub(super) fn total_source_rows(plans: &[TablePlan]) -> i64 {
    plans.iter().map(|plan| plan.source_rows).sum()
}

pub(super) async fn ensure_target_empty<C>(target: &C, plans: &[TablePlan]) -> Result<()>
where
    C: ConnectionTrait,
{
    let backend = target.get_database_backend();
    let mut nonempty = Vec::new();
    for plan in plans {
        let rows = count_rows(target, backend, &plan.name).await?;
        if rows > 0 {
            nonempty.push(format!("{}={rows}", plan.name));
        }
    }
    if nonempty.is_empty() {
        return Ok(());
    }
    Err(AsterError::validation_error(format!(
        "target database must be empty before migration; found rows in {}",
        nonempty.join(", ")
    )))
}
