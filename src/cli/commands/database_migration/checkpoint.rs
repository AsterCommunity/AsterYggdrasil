//! `database-migrate` 的断点续传检查点管理。
//!
//! 这里负责创建、加载、更新和失败标记迁移检查点，让中断后的数据复制
//! 可以从已提交的位置继续。

use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, Statement,
    entity::prelude::DeriveIden,
    sea_query::{Alias, Expr, ExprTrait, Query, Value},
};

use crate::cli::common::database::migration_database_error;
use crate::cli::common::database::{
    quote_ident, quote_literal, redact_database_url, scalar_i64, source_table_names,
};
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_crypto::sha256_hex;

use super::args::DatabaseMigrateArgs;
use super::helpers::now_ms;
use super::model::{MigrationCheckpoint, MigrationMode, TablePlan};
use super::plan::CHECKPOINT_TABLE;
use super::plan::ensure_target_empty;
use super::plan::total_source_rows;

#[derive(DeriveIden)]
enum CheckpointColumn {
    MigrationKey,
    SourceDatabaseUrl,
    TargetDatabaseUrl,
    Mode,
    Status,
    Stage,
    CurrentTable,
    CurrentTableIndex,
    CurrentTableOffset,
    CopiedRows,
    TotalRows,
    PlanJson,
    ResultJson,
    LastError,
    HeartbeatAtMs,
    UpdatedAtMs,
}

#[derive(Debug)]
pub(super) struct InitializedCheckpoint {
    pub(super) checkpoint: MigrationCheckpoint,
    pub(super) resumed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VerifyCheckpointState {
    None,
    Incomplete,
    Superseded,
}

/// Creates the checkpoint table in the target database when it does not exist.
pub(super) async fn ensure_checkpoint_table(target: &DatabaseConnection) -> Result<()> {
    let backend = target.get_database_backend();
    let mut sql = format!(
        "CREATE TABLE IF NOT EXISTS {} (\
            {} VARCHAR(64) PRIMARY KEY, {} TEXT NOT NULL, {} TEXT NOT NULL, \
            {} VARCHAR(32) NOT NULL, {} VARCHAR(32) NOT NULL, {} VARCHAR(32) NOT NULL, \
            {} VARCHAR(255) NULL, {} BIGINT NOT NULL DEFAULT 0, \
            {} BIGINT NOT NULL DEFAULT 0, {} BIGINT NOT NULL DEFAULT 0, \
            {} BIGINT NOT NULL DEFAULT 0, {} TEXT NOT NULL, {} TEXT NULL, {} TEXT NULL, \
            {} BIGINT NOT NULL DEFAULT 0, {} BIGINT NOT NULL DEFAULT 0\
        )",
        quote_ident(backend, CHECKPOINT_TABLE),
        quote_ident(backend, "migration_key"),
        quote_ident(backend, "source_database_url"),
        quote_ident(backend, "target_database_url"),
        quote_ident(backend, "mode"),
        quote_ident(backend, "status"),
        quote_ident(backend, "stage"),
        quote_ident(backend, "current_table"),
        quote_ident(backend, "current_table_index"),
        quote_ident(backend, "current_table_offset"),
        quote_ident(backend, "copied_rows"),
        quote_ident(backend, "total_rows"),
        quote_ident(backend, "plan_json"),
        quote_ident(backend, "result_json"),
        quote_ident(backend, "last_error"),
        quote_ident(backend, "heartbeat_at_ms"),
        quote_ident(backend, "updated_at_ms")
    );
    if backend == DbBackend::MySql {
        sql.push_str(" ENGINE=InnoDB");
    }
    target
        .execute_raw(Statement::from_string(backend, sql))
        .await
        .map_aster_err(migration_database_error)?;
    Ok(())
}

pub(super) async fn verify_checkpoint_state(
    target: &DatabaseConnection,
    migration_key: &str,
) -> Result<VerifyCheckpointState> {
    let backend = target.get_database_backend();
    if !source_table_names(target, backend)
        .await?
        .iter()
        .any(|name| name == CHECKPOINT_TABLE)
    {
        return Ok(VerifyCheckpointState::None);
    }
    if let Some(checkpoint) = load_checkpoint(target, migration_key).await?
        && checkpoint.status == "superseded"
    {
        return Ok(VerifyCheckpointState::Superseded);
    }
    // Other attempts with durable copied rows still block verification, even
    // when this source has no checkpoint or its own attempt completed.
    let incomplete = scalar_i64(target, backend, &format!(
        "SELECT COUNT(*) FROM {} WHERE status NOT IN ('completed', 'attention') AND (migration_key = {} OR copied_rows > 0)",
        quote_ident(backend, CHECKPOINT_TABLE), quote_literal(migration_key)
    )).await? > 0;
    Ok(if incomplete {
        VerifyCheckpointState::Incomplete
    } else {
        VerifyCheckpointState::None
    })
}

/// Check existing rows before any target schema migrations can mutate them.
pub(super) async fn preflight_target(
    target: &DatabaseConnection,
    plans: &[TablePlan],
    migration_key: &str,
) -> Result<()> {
    let backend = target.get_database_backend();
    let tables = source_table_names(target, backend).await?;
    if tables.iter().any(|name| name == CHECKPOINT_TABLE)
        && let Some(checkpoint) = load_checkpoint(target, migration_key).await?
    {
        if checkpoint.status == "superseded" {
            return Err(AsterError::validation_error(
                "migration checkpoint was superseded by another migration; use a fresh empty target",
            ));
        }
        if checkpoint.status != "completed" {
            validate_checkpoint_plan(&checkpoint, plans)?;
            return Ok(());
        }
        return Err(AsterError::validation_error(
            "migration checkpoint is completed; use an empty target database for a new migration, or verify-only to inspect it",
        ));
    }
    for plan in plans {
        if tables.contains(&plan.name)
            && scalar_i64(
                target,
                backend,
                &format!("SELECT COUNT(*) FROM {}", quote_ident(backend, &plan.name)),
            )
            .await?
                > 0
        {
            return Err(AsterError::validation_error(format!(
                "target table {} must be empty; use an empty target database",
                plan.name
            )));
        }
    }
    Ok(())
}

/// Rows and checkpoints must participate in the same transaction on MySQL.
pub(super) async fn validate_transactional_tables(
    target: &DatabaseConnection,
    plans: &[TablePlan],
) -> Result<()> {
    let backend = target.get_database_backend();
    if backend != DbBackend::MySql {
        return Ok(());
    }
    let tables = plans
        .iter()
        .map(|plan| plan.name.as_str())
        .chain(std::iter::once(CHECKPOINT_TABLE))
        .map(quote_literal)
        .collect::<Vec<_>>()
        .join(",");
    if scalar_i64(target, backend, &format!("SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name IN ({tables}) AND (engine IS NULL OR engine <> 'InnoDB')")).await? > 0 {
        return Err(AsterError::validation_error("migration requires InnoDB target tables and checkpoint for transactional resume"));
    }
    Ok(())
}

/// Loads an existing apply-mode checkpoint or initializes a new one for this plan.
pub(super) async fn initialize_checkpoint(
    args: &DatabaseMigrateArgs,
    target: &DatabaseConnection,
    plans: &[TablePlan],
    migration_key: &str,
) -> Result<InitializedCheckpoint> {
    let total_rows = total_source_rows(plans);
    let plan_json = serde_json::to_string(plans).map_err(|error| {
        AsterError::internal_error(format!("failed to serialize migration plan: {error}"))
    })?;

    if let Some(mut checkpoint) = load_checkpoint(target, migration_key).await? {
        if checkpoint.status == "superseded" {
            return Err(AsterError::validation_error(
                "migration checkpoint was superseded by another migration; use a fresh empty target",
            ));
        }
        if checkpoint.status == "completed" {
            return Err(AsterError::validation_error(
                "migration checkpoint is completed; use an empty target database for a new migration, or verify-only to inspect it",
            ));
        }
        validate_checkpoint_plan(&checkpoint, plans)?;

        checkpoint.plan_json = plan_json;
        checkpoint.status = "running".to_string();
        checkpoint.last_error = None;
        checkpoint.total_rows = total_rows;
        checkpoint.updated_at_ms = now_ms();
        checkpoint.heartbeat_at_ms = checkpoint.updated_at_ms;
        update_checkpoint(target, &checkpoint).await?;
        return Ok(InitializedCheckpoint {
            checkpoint,
            resumed: true,
        });
    }

    ensure_target_empty(target, plans).await?;
    let now = now_ms();
    let checkpoint = MigrationCheckpoint {
        migration_key: migration_key.to_owned(),
        source_database_url: redact_database_url(&args.source_database_url),
        target_database_url: redact_database_url(&args.target_database_url),
        mode: MigrationMode::Apply.as_str().to_string(),
        status: "running".to_string(),
        stage: "data_copy".to_string(),
        current_table: None,
        current_table_index: 0,
        current_table_offset: 0,
        copied_rows: 0,
        total_rows,
        plan_json,
        result_json: None,
        last_error: None,
        heartbeat_at_ms: now,
        updated_at_ms: now,
    };
    let txn = aster_forge_db::transaction::begin_write(target)
        .await
        .map_aster_err(migration_database_error)?;
    #[expect(
        clippy::disallowed_methods,
        reason = "the migration CLI runs alone under the cross-process migration lock (AsterForge #543)"
    )]
    let supersede = Query::update()
        .table(Alias::new(CHECKPOINT_TABLE))
        .value(CheckpointColumn::Status, "superseded")
        .value(CheckpointColumn::Stage, "superseded")
        .value(CheckpointColumn::UpdatedAtMs, now)
        .and_where(Expr::col(CheckpointColumn::MigrationKey).ne(migration_key))
        .and_where(Expr::col(CheckpointColumn::CopiedRows).eq(0))
        .and_where(Expr::col(CheckpointColumn::Status).is_not_in([
            "completed",
            "attention",
            "superseded",
        ]))
        .to_owned();
    txn.execute(&supersede)
        .await
        .map_aster_err(migration_database_error)?;
    insert_checkpoint(&txn, &checkpoint).await?;
    aster_forge_db::transaction::commit(txn)
        .await
        .map_aster_err(migration_database_error)?;
    Ok(InitializedCheckpoint {
        checkpoint,
        resumed: false,
    })
}

fn validate_checkpoint_plan(checkpoint: &MigrationCheckpoint, plans: &[TablePlan]) -> Result<()> {
    let plan_json = serde_json::to_string(plans)
        .map_err(|_| AsterError::internal_error("failed to serialize migration plan"))?;
    if checkpoint.plan_json != plan_json
        && (checkpoint.copied_rows != 0 || checkpoint.current_table_index != 0)
    {
        return Err(AsterError::validation_error(
            "existing checkpoint does not match the current source plan; target must be reset before retrying",
        ));
    }
    Ok(())
}

pub(super) async fn update_checkpoint<C>(db: &C, checkpoint: &MigrationCheckpoint) -> Result<()>
where
    C: ConnectionTrait,
{
    #[expect(
        clippy::disallowed_methods,
        reason = "the migration CLI runs alone under the cross-process migration lock (AsterForge #543)"
    )]
    let statement = Query::update()
        .table(Alias::new(CHECKPOINT_TABLE))
        .value(
            CheckpointColumn::SourceDatabaseUrl,
            checkpoint.source_database_url.clone(),
        )
        .value(
            CheckpointColumn::TargetDatabaseUrl,
            checkpoint.target_database_url.clone(),
        )
        .value(CheckpointColumn::Mode, checkpoint.mode.clone())
        .value(CheckpointColumn::Status, checkpoint.status.clone())
        .value(CheckpointColumn::Stage, checkpoint.stage.clone())
        .value(
            CheckpointColumn::CurrentTable,
            optional_string_expr(&checkpoint.current_table),
        )
        .value(
            CheckpointColumn::CurrentTableIndex,
            checkpoint.current_table_index,
        )
        .value(
            CheckpointColumn::CurrentTableOffset,
            checkpoint.current_table_offset,
        )
        .value(CheckpointColumn::CopiedRows, checkpoint.copied_rows)
        .value(CheckpointColumn::TotalRows, checkpoint.total_rows)
        .value(CheckpointColumn::PlanJson, checkpoint.plan_json.clone())
        .value(
            CheckpointColumn::ResultJson,
            optional_string_expr(&checkpoint.result_json),
        )
        .value(
            CheckpointColumn::LastError,
            optional_string_expr(&checkpoint.last_error),
        )
        .value(CheckpointColumn::HeartbeatAtMs, checkpoint.heartbeat_at_ms)
        .value(CheckpointColumn::UpdatedAtMs, checkpoint.updated_at_ms)
        .and_where(
            Expr::col(CheckpointColumn::MigrationKey)
                .eq(Expr::val(checkpoint.migration_key.clone())),
        )
        .to_owned();

    db.execute(&statement)
        .await
        .map_aster_err(migration_database_error)?;
    Ok(())
}

pub(super) async fn mark_checkpoint_failed(
    target: &DatabaseConnection,
    checkpoint: &mut MigrationCheckpoint,
    error: &AsterError,
) -> Result<()> {
    // Never write progress here: a commit may still be completing after a
    // connection error. The row lock serializes this status-only update with it.
    let now = now_ms();
    #[expect(
        clippy::disallowed_methods,
        reason = "the migration CLI runs alone under the cross-process migration lock (AsterForge #543)"
    )]
    let statement = Query::update()
        .table(Alias::new(CHECKPOINT_TABLE))
        .value(CheckpointColumn::Status, "failed")
        .value(CheckpointColumn::LastError, error.message())
        .value(CheckpointColumn::UpdatedAtMs, now)
        .value(CheckpointColumn::HeartbeatAtMs, now)
        .and_where(Expr::col(CheckpointColumn::MigrationKey).eq(checkpoint.migration_key.clone()))
        .and_where(Expr::col(CheckpointColumn::Status).is_not_in(["completed", "attention"]))
        .to_owned();
    target
        .execute(&statement)
        .await
        .map_aster_err(migration_database_error)?;
    Ok(())
}

pub(super) fn resume_message(checkpoint: &MigrationCheckpoint) -> String {
    match checkpoint.current_table.as_deref() {
        Some(table) => format!(
            "resuming checkpoint {} at {} offset {} ({}/{})",
            checkpoint.migration_key,
            table,
            checkpoint.current_table_offset,
            checkpoint.copied_rows,
            checkpoint.total_rows
        ),
        None => format!(
            "resuming checkpoint {} at table index {} ({}/{})",
            checkpoint.migration_key,
            checkpoint.current_table_index,
            checkpoint.copied_rows,
            checkpoint.total_rows
        ),
    }
}

async fn load_checkpoint(
    target: &DatabaseConnection,
    migration_key: &str,
) -> Result<Option<MigrationCheckpoint>> {
    let backend = target.get_database_backend();
    let migration_key_placeholder = migration_key_placeholder(backend);
    let sql = format!(
        "SELECT \
            {migration_key_col}, {source_col}, {target_col}, {mode_col}, {status_col}, {stage_col}, \
            {current_table_col}, {current_table_index_col}, {current_table_offset_col}, \
            {copied_rows_col}, {total_rows_col}, {plan_json_col}, {result_json_col}, \
            {last_error_col}, {heartbeat_col}, {updated_col} \
         FROM {table_name} \
         WHERE {migration_key_col} = {migration_key_placeholder}",
        migration_key_col = quote_ident(backend, "migration_key"),
        source_col = quote_ident(backend, "source_database_url"),
        target_col = quote_ident(backend, "target_database_url"),
        mode_col = quote_ident(backend, "mode"),
        status_col = quote_ident(backend, "status"),
        stage_col = quote_ident(backend, "stage"),
        current_table_col = quote_ident(backend, "current_table"),
        current_table_index_col = quote_ident(backend, "current_table_index"),
        current_table_offset_col = quote_ident(backend, "current_table_offset"),
        copied_rows_col = quote_ident(backend, "copied_rows"),
        total_rows_col = quote_ident(backend, "total_rows"),
        plan_json_col = quote_ident(backend, "plan_json"),
        result_json_col = quote_ident(backend, "result_json"),
        last_error_col = quote_ident(backend, "last_error"),
        heartbeat_col = quote_ident(backend, "heartbeat_at_ms"),
        updated_col = quote_ident(backend, "updated_at_ms"),
        table_name = quote_ident(backend, CHECKPOINT_TABLE),
    );

    let Some(row) = target
        .query_one_raw(Statement::from_sql_and_values(
            backend,
            sql,
            [migration_key.into()],
        ))
        .await
        .map_aster_err(migration_database_error)?
    else {
        return Ok(None);
    };

    Ok(Some(MigrationCheckpoint {
        migration_key: row
            .try_get_by_index::<String>(0)
            .map_aster_err(migration_database_error)?,
        source_database_url: redact_database_url(
            &row.try_get_by_index::<String>(1)
                .map_aster_err(migration_database_error)?,
        ),
        target_database_url: redact_database_url(
            &row.try_get_by_index::<String>(2)
                .map_aster_err(migration_database_error)?,
        ),
        mode: row
            .try_get_by_index::<String>(3)
            .map_aster_err(migration_database_error)?,
        status: row
            .try_get_by_index::<String>(4)
            .map_aster_err(migration_database_error)?,
        stage: row
            .try_get_by_index::<String>(5)
            .map_aster_err(migration_database_error)?,
        current_table: row
            .try_get_by_index::<Option<String>>(6)
            .map_aster_err(migration_database_error)?,
        current_table_index: row
            .try_get_by_index::<i64>(7)
            .map_aster_err(migration_database_error)?,
        current_table_offset: row
            .try_get_by_index::<i64>(8)
            .map_aster_err(migration_database_error)?,
        copied_rows: row
            .try_get_by_index::<i64>(9)
            .map_aster_err(migration_database_error)?,
        total_rows: row
            .try_get_by_index::<i64>(10)
            .map_aster_err(migration_database_error)?,
        plan_json: row
            .try_get_by_index::<String>(11)
            .map_aster_err(migration_database_error)?,
        result_json: row
            .try_get_by_index::<Option<String>>(12)
            .map_aster_err(migration_database_error)?,
        last_error: row
            .try_get_by_index::<Option<String>>(13)
            .map_aster_err(migration_database_error)?,
        heartbeat_at_ms: row
            .try_get_by_index::<i64>(14)
            .map_aster_err(migration_database_error)?,
        updated_at_ms: row
            .try_get_by_index::<i64>(15)
            .map_aster_err(migration_database_error)?,
    }))
}

async fn insert_checkpoint<C>(db: &C, checkpoint: &MigrationCheckpoint) -> Result<()>
where
    C: ConnectionTrait,
{
    let statement = Query::insert()
        .into_table(Alias::new(CHECKPOINT_TABLE))
        .columns([
            CheckpointColumn::MigrationKey,
            CheckpointColumn::SourceDatabaseUrl,
            CheckpointColumn::TargetDatabaseUrl,
            CheckpointColumn::Mode,
            CheckpointColumn::Status,
            CheckpointColumn::Stage,
            CheckpointColumn::CurrentTable,
            CheckpointColumn::CurrentTableIndex,
            CheckpointColumn::CurrentTableOffset,
            CheckpointColumn::CopiedRows,
            CheckpointColumn::TotalRows,
            CheckpointColumn::PlanJson,
            CheckpointColumn::ResultJson,
            CheckpointColumn::LastError,
            CheckpointColumn::HeartbeatAtMs,
            CheckpointColumn::UpdatedAtMs,
        ])
        .values([
            checkpoint.migration_key.clone().into(),
            checkpoint.source_database_url.clone().into(),
            checkpoint.target_database_url.clone().into(),
            checkpoint.mode.clone().into(),
            checkpoint.status.clone().into(),
            checkpoint.stage.clone().into(),
            optional_string_expr(&checkpoint.current_table),
            checkpoint.current_table_index.into(),
            checkpoint.current_table_offset.into(),
            checkpoint.copied_rows.into(),
            checkpoint.total_rows.into(),
            checkpoint.plan_json.clone().into(),
            optional_string_expr(&checkpoint.result_json),
            optional_string_expr(&checkpoint.last_error),
            checkpoint.heartbeat_at_ms.into(),
            checkpoint.updated_at_ms.into(),
        ])
        .map_aster_err(migration_database_error)?
        .to_owned();

    db.execute(&statement)
        .await
        .map_aster_err(migration_database_error)?;
    Ok(())
}

fn optional_string_expr(value: &Option<String>) -> Expr {
    Expr::value(Value::String(value.clone()))
}

fn migration_key_placeholder(backend: sea_orm::DbBackend) -> &'static str {
    match backend {
        sea_orm::DbBackend::Postgres => "$1",
        sea_orm::DbBackend::MySql | sea_orm::DbBackend::Sqlite => "?",
        _ => "?",
    }
}

fn build_migration_key(
    source_database_url: &str,
    target_database_url: &str,
    mode: MigrationMode,
) -> String {
    fn identity(url: &str) -> String {
        let Some(rest) = url
            .strip_prefix("sqlite://")
            .or_else(|| url.strip_prefix("sqlite:"))
        else {
            let Ok(mut parsed) = url::Url::parse(url) else {
                return url.to_string();
            };
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the identity only strips credentials; a URL that cannot carry them has none"
            )]
            let _ = parsed.set_username("");
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the identity only strips credentials; a URL that cannot carry them has none"
            )]
            let _ = parsed.set_password(None);
            parsed.set_fragment(None);
            let options = parsed
                .query_pairs()
                .filter(|(key, _)| {
                    !matches!(
                        key.as_ref(),
                        "user" | "username" | "password" | "pass" | "pwd"
                    )
                })
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect::<Vec<_>>();
            parsed.set_query(None);
            if !options.is_empty() {
                parsed.query_pairs_mut().extend_pairs(options);
            }
            return parsed.to_string();
        };
        let raw = rest.split('?').next().unwrap_or_default();
        let Ok(decoded) = urlencoding::decode(raw) else {
            return url.to_string();
        };
        let Ok(path) = std::path::Path::new(decoded.as_ref()).canonicalize() else {
            return url.to_string();
        };
        format!("sqlite:{}", path.display())
    }
    let key = format!(
        "{}\n{}\n{}",
        identity(source_database_url),
        identity(target_database_url),
        mode.as_str()
    );
    sha256_hex(key.as_bytes())
}

/// Authentication may select a different schema through PostgreSQL's `$user`
/// search path. Bind resume to what both connections actually resolve.
pub(super) async fn resolved_migration_key(
    args: &DatabaseMigrateArgs,
    source: &DatabaseConnection,
    target: &DatabaseConnection,
) -> Result<String> {
    let mut identity = build_migration_key(
        &args.source_database_url,
        &args.target_database_url,
        MigrationMode::Apply,
    );
    for db in [source, target] {
        if db.get_database_backend() == DbBackend::Postgres {
            let row = db
                .query_one_raw(Statement::from_string(
                    DbBackend::Postgres,
                    "SELECT json_build_array(current_database(), current_schema())::text",
                ))
                .await
                .map_aster_err(migration_database_error)?
                .ok_or_else(|| {
                    AsterError::database_operation("missing database/schema identity")
                })?;
            let schema: String = row
                .try_get_by_index(0)
                .map_aster_err(migration_database_error)?;
            identity.push('\n');
            identity.push_str(&schema);
        }
    }
    Ok(sha256_hex(identity.as_bytes()))
}

#[cfg(test)]
mod tests {
    use sea_orm::{Database, DbBackend};

    use super::*;

    #[tokio::test]
    async fn checkpoint_insert_update_bind_values_without_sql_literal_concatenation() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        assert_eq!(
            verify_checkpoint_state(&db, "checkpoint-key")
                .await
                .unwrap(),
            VerifyCheckpointState::None
        );
        ensure_checkpoint_table(&db).await.unwrap();
        assert_eq!(
            verify_checkpoint_state(&db, "checkpoint-key")
                .await
                .unwrap(),
            VerifyCheckpointState::None
        );

        let mut checkpoint = MigrationCheckpoint {
            migration_key: "checkpoint-key".to_string(),
            source_database_url: "sqlite:///.../source's.db?mode=rwc".to_string(),
            target_database_url: "sqlite:///.../target\\path.db?mode=rwc".to_string(),
            mode: "apply".to_string(),
            status: "running".to_string(),
            stage: "data_copy".to_string(),
            current_table: Some("protextures'quoted".to_string()),
            current_table_index: 1,
            current_table_offset: 2,
            copied_rows: 3,
            total_rows: 4,
            plan_json: r#"[{"name":"textures'quoted"}]"#.to_string(),
            result_json: None,
            last_error: Some("first line\nsecond line's detail".to_string()),
            heartbeat_at_ms: 5,
            updated_at_ms: 6,
        };

        insert_checkpoint(&db, &checkpoint).await.unwrap();
        let loaded = load_checkpoint(&db, &checkpoint.migration_key)
            .await
            .unwrap()
            .expect("checkpoint should be inserted");
        assert_eq!(loaded.source_database_url, checkpoint.source_database_url);
        assert_eq!(loaded.target_database_url, checkpoint.target_database_url);
        assert_eq!(loaded.current_table, checkpoint.current_table);
        assert_eq!(loaded.plan_json, checkpoint.plan_json);
        assert_eq!(loaded.result_json, None);
        assert_eq!(loaded.last_error, checkpoint.last_error);

        checkpoint.status = "failed".to_string();
        checkpoint.current_table = None;
        checkpoint.result_json = Some(r#"{"ready":false,"note":"quoted'value"}"#.to_string());
        checkpoint.last_error = None;
        checkpoint.copied_rows = 9;
        checkpoint.heartbeat_at_ms = 10;
        checkpoint.updated_at_ms = 11;
        update_checkpoint(&db, &checkpoint).await.unwrap();

        let updated = load_checkpoint(&db, &checkpoint.migration_key)
            .await
            .unwrap()
            .expect("checkpoint should still exist");
        assert_eq!(updated.status, "failed");
        assert_eq!(updated.current_table, None);
        assert_eq!(updated.result_json, checkpoint.result_json);
        assert_eq!(updated.last_error, None);
        assert_eq!(updated.copied_rows, 9);
        assert_eq!(updated.heartbeat_at_ms, 10);
        assert_eq!(updated.updated_at_ms, 11);

        // An uncommitted in-memory candidate must never overwrite durable progress.
        checkpoint.current_table_offset = 999;
        checkpoint.copied_rows = 999;
        mark_checkpoint_failed(
            &db,
            &mut checkpoint,
            &AsterError::internal_error("fixture failure"),
        )
        .await
        .unwrap();
        let failed = load_checkpoint(&db, &checkpoint.migration_key)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(failed.current_table_offset, updated.current_table_offset);
        assert_eq!(failed.copied_rows, updated.copied_rows);
        assert_eq!(failed.last_error.as_deref(), Some("fixture failure"));

        checkpoint.status = "completed".into();
        checkpoint.copied_rows = 12;
        checkpoint.last_error = None;
        update_checkpoint(&db, &checkpoint).await.unwrap();
        checkpoint.copied_rows = 0;
        mark_checkpoint_failed(
            &db,
            &mut checkpoint,
            &AsterError::internal_error("late error"),
        )
        .await
        .unwrap();
        let completed = load_checkpoint(&db, &checkpoint.migration_key)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.copied_rows, 12);
        assert_eq!(completed.last_error, None);

        for (status, expected) in [
            ("running", VerifyCheckpointState::Incomplete),
            ("failed", VerifyCheckpointState::Incomplete),
            ("superseded", VerifyCheckpointState::Superseded),
            ("attention", VerifyCheckpointState::None),
            ("completed", VerifyCheckpointState::None),
        ] {
            checkpoint.status = status.into();
            update_checkpoint(&db, &checkpoint).await.unwrap();
            assert_eq!(
                verify_checkpoint_state(&db, &checkpoint.migration_key)
                    .await
                    .unwrap(),
                expected,
                "{status}"
            );
        }
        checkpoint.migration_key = "other-source".into();
        checkpoint.status = "failed".into();
        checkpoint.copied_rows = 1;
        insert_checkpoint(&db, &checkpoint).await.unwrap();
        for key in ["checkpoint-key", "unknown-source"] {
            assert_eq!(
                verify_checkpoint_state(&db, key).await.unwrap(),
                VerifyCheckpointState::Incomplete,
                "another data-bearing failed attempt must block {key}"
            );
        }
        checkpoint.copied_rows = 0;
        update_checkpoint(&db, &checkpoint).await.unwrap();
        assert_eq!(
            verify_checkpoint_state(&db, "checkpoint-key")
                .await
                .unwrap(),
            VerifyCheckpointState::None,
            "another zero-progress attempt must not block a completed migration"
        );

        assert_eq!(db.get_database_backend(), DbBackend::Sqlite);
    }

    #[test]
    fn checkpoint_identity_ignores_credentials_but_retains_database_and_schema_options() {
        let key = |url| build_migration_key(url, "sqlite:target.db", MigrationMode::Apply);
        assert_eq!(
            key("postgres://old:password@db/app?options=-csearch_path%3Dpublic"),
            key("postgres://new:rotated@db/app?options=-csearch_path%3Dpublic")
        );
        assert_ne!(
            key("postgres://db/app?options=-csearch_path%3Da"),
            key("postgres://db/app?options=-csearch_path%3Db")
        );
        assert_ne!(key("postgres://db/app"), key("postgres://db/other"));
        assert_eq!(
            key("mysql://old:password@db/app"),
            key("mysql://new:rotated@db/app")
        );
    }

    #[test]
    fn checkpoint_migration_key_placeholder_matches_backend() {
        assert_eq!(migration_key_placeholder(DbBackend::Postgres), "$1");
        assert_eq!(migration_key_placeholder(DbBackend::MySql), "?");
        assert_eq!(migration_key_placeholder(DbBackend::Sqlite), "?");
    }
}
