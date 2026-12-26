//! `database-migrate` 的批量复制与断点续传执行。
//!
//! 这里按表顺序分批读取源库、写入目标库，并在每批提交后推进检查点状态。

use std::collections::BTreeMap;

use aster_forge_db::ExecuteSql as _;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, Value};

use crate::cli::common::database::migration_database_error;
use crate::cli::common::database::{quote_ident, quote_literal, scalar_i64};
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_utils::numbers::{i64_to_usize, usize_to_i64};

use super::convert::decode_row_values;
use crate::cli::commands::database_migration::checkpoint::update_checkpoint;
use crate::cli::commands::database_migration::helpers::now_ms;
use crate::cli::commands::database_migration::model::{
    BindingKind, MigrationCheckpoint, TablePlan,
};
use crate::cli::commands::database_migration::plan::{
    COPY_BATCH_SIZE_ENV, DEFAULT_COPY_BATCH_SIZE, FAIL_AFTER_BATCHES_ENV,
};
use crate::cli::commands::database_migration::progress::ProgressReporter;
use crate::cli::commands::database_migration::schema::{
    binding_kind_from_raw_type, load_column_type_rows,
};

/// Copies all planned tables in batches and persists checkpoint progress after each commit.
pub(super) async fn copy_tables_with_resume(
    source: &DatabaseConnection,
    target: &DatabaseConnection,
    plans: &[TablePlan],
    target_type_hints: &BTreeMap<String, BTreeMap<String, BindingKind>>,
    checkpoint: &mut MigrationCheckpoint,
    progress: &ProgressReporter,
) -> Result<()> {
    let batch_size = parse_positive_i64_env(COPY_BATCH_SIZE_ENV, DEFAULT_COPY_BATCH_SIZE)?;
    let fail_after_batches = fail_after_batches()?;
    let source_backend = source.get_database_backend();
    let start_table_index = i64_to_usize(
        std::cmp::max(checkpoint.current_table_index, 0),
        "migration checkpoint current_table_index",
    )?;
    let mut committed_batches = 0_i64;

    for (table_index, plan) in plans.iter().enumerate().skip(start_table_index) {
        let type_hints = target_type_hints.get(&plan.name).ok_or_else(|| {
            AsterError::validation_error(format!(
                "missing target column type hints for table '{}'",
                plan.name
            ))
        })?;
        let mut offset = if table_index == start_table_index {
            checkpoint.current_table_offset
        } else {
            0
        };

        checkpoint.stage = "data_copy".to_string();
        checkpoint.status = "running".to_string();
        checkpoint.current_table = Some(plan.name.clone());
        checkpoint.current_table_index = usize_to_i64(table_index, "migration table index")?;
        checkpoint.current_table_offset = offset;
        checkpoint.updated_at_ms = now_ms();
        checkpoint.heartbeat_at_ms = checkpoint.updated_at_ms;
        update_checkpoint(target, checkpoint).await?;

        while offset < plan.source_rows {
            let rows =
                fetch_source_batch(source, source_backend, plan, type_hints, offset, batch_size)
                    .await?;
            if rows.is_empty() {
                return Err(AsterError::validation_error(format!(
                    "source table '{}' changed during copy; keep the source offline",
                    plan.name
                )));
            }

            let txn = aster_forge_db::transaction::begin_write(target)
                .await
                .map_aster_err(migration_database_error)?;
            if target.get_database_backend() == DbBackend::MySql {
                prepare_mysql_batch(&txn).await?;
            }
            insert_batch(&txn, plan, &rows, type_hints)
                .await
                .map_err(|error| {
                    AsterError::database_operation(format!(
                        "failed to write target batch for '{}': {error}",
                        plan.name
                    ))
                })?;

            let row_count = usize_to_i64(rows.len(), "source batch row count")?;
            let mut committed = checkpoint.clone();
            committed.current_table = Some(plan.name.clone());
            committed.current_table_index = usize_to_i64(table_index, "migration table index")?;
            committed.current_table_offset = offset.saturating_add(row_count);
            committed.copied_rows = committed.copied_rows.saturating_add(row_count);
            committed.updated_at_ms = now_ms();
            committed.heartbeat_at_ms = committed.updated_at_ms;
            update_checkpoint(&txn, &committed).await?;
            aster_forge_db::transaction::commit(txn)
                .await
                .map_aster_err(migration_database_error)?;
            offset = committed.current_table_offset;
            *checkpoint = committed;

            progress.batch(
                table_index,
                plans.len(),
                plan,
                offset,
                checkpoint.copied_rows,
                checkpoint.total_rows,
            );

            committed_batches = committed_batches.saturating_add(1);
            if let Some(limit) = fail_after_batches
                && committed_batches >= limit
            {
                return Err(AsterError::internal_error(
                    "forced failure after committed batch for resume-path verification",
                ));
            }
        }

        checkpoint.current_table = None;
        checkpoint.current_table_index =
            usize_to_i64(table_index.saturating_add(1), "next migration table index")?;
        checkpoint.current_table_offset = 0;
        checkpoint.updated_at_ms = now_ms();
        checkpoint.heartbeat_at_ms = checkpoint.updated_at_ms;
        update_checkpoint(target, checkpoint).await?;
    }

    Ok(())
}

/// Resets target-side auto-increment sequences after table data has been copied.
pub(super) async fn reset_sequences(
    target: &DatabaseConnection,
    plans: &[TablePlan],
) -> Result<()> {
    let backend = target.get_database_backend();
    for plan in plans.iter().filter(|plan| plan.sequence_reset) {
        match backend {
            DbBackend::Postgres => {
                let table_ident = quote_ident(DbBackend::Postgres, &plan.name);
                let sql = format!(
                    "SELECT setval( \
                        pg_get_serial_sequence({}, {}), \
                        GREATEST(COALESCE((SELECT MAX(id) FROM {table_ident}), 1), 1), \
                        EXISTS (SELECT 1 FROM {table_ident} WHERE id >= 1) \
                    )",
                    quote_literal(&plan.name),
                    quote_literal("id"),
                );
                target
                    .execute_raw(Statement::from_string(DbBackend::Postgres, sql))
                    .await
                    .map_aster_err(migration_database_error)?;
            }
            DbBackend::MySql => {
                let next_id = scalar_i64(
                    target,
                    DbBackend::MySql,
                    &format!(
                        "SELECT COALESCE(MAX(id), 0) + 1 FROM {}",
                        quote_ident(DbBackend::MySql, &plan.name)
                    ),
                )
                .await?;
                let sql = format!(
                    "ALTER TABLE {} AUTO_INCREMENT = {}",
                    quote_ident(DbBackend::MySql, &plan.name),
                    std::cmp::max(next_id, 1)
                );
                target
                    .execute_raw(Statement::from_string(DbBackend::MySql, sql))
                    .await
                    .map_aster_err(migration_database_error)?;
            }
            DbBackend::Sqlite => {}
            _ => {
                return Err(AsterError::validation_error(
                    "unsupported database backend for sequence reset",
                ));
            }
        }
    }
    Ok(())
}

pub(super) async fn load_target_type_hints(
    target: &DatabaseConnection,
    backend: DbBackend,
    plans: &[TablePlan],
) -> Result<BTreeMap<String, BTreeMap<String, BindingKind>>> {
    let mut table_hints = BTreeMap::new();
    for plan in plans {
        let rows = load_column_type_rows(target, backend, &plan.name).await?;
        let mut hints = BTreeMap::new();
        for (column_name, raw_type) in rows {
            let mut kind = binding_kind_from_raw_type(backend, &raw_type);
            if matches!(kind, BindingKind::TimestampWithTimeZone)
                && matches!(backend, DbBackend::Postgres | DbBackend::MySql)
            {
                let precision = raw_type
                    .split_once('(')
                    .and_then(|(_, rest)| rest.strip_suffix(')'))
                    .and_then(|digits| digits.parse::<u32>().ok())
                    .unwrap_or(if backend == DbBackend::Postgres { 6 } else { 0 });
                kind = BindingKind::TimestampPrecision(precision);
            }
            hints.insert(column_name, kind);
        }

        for column in &plan.columns {
            if !hints.contains_key(&column.name) {
                return Err(AsterError::validation_error(format!(
                    "target table '{}' is missing column '{}'",
                    plan.name, column.name
                )));
            }
        }

        table_hints.insert(plan.name.clone(), hints);
    }

    Ok(table_hints)
}

async fn fetch_source_batch(
    source: &DatabaseConnection,
    source_backend: DbBackend,
    plan: &TablePlan,
    target_type_hints: &BTreeMap<String, BindingKind>,
    offset: i64,
    limit: i64,
) -> Result<Vec<Vec<Value>>> {
    let select_columns = plan
        .columns
        .iter()
        .map(|column| {
            let name = quote_ident(source_backend, &column.name);
            if matches!(column.binding_kind, BindingKind::Bool) {
                if source_backend == DbBackend::Sqlite {
                    // SQLite's NUMERIC affinity can retain non-integral REAL values
                    // in BOOLEAN columns. Preserve only legal integer values; route
                    // all other storage classes through the decoder's invalid-value
                    // path without exposing the original cell.
                    format!("CASE WHEN typeof({name}) IN ('integer', 'null') THEN {name} ELSE 2 END AS {name}")
                } else {
                    name
                }
            } else if matches!(column.binding_kind, BindingKind::Json | BindingKind::Jsonb) {
                format!(
                    "CAST({name} AS {}) AS {name}",
                    if source_backend == DbBackend::MySql {
                        "CHAR"
                    } else {
                        "TEXT"
                    }
                )
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let order_by = if plan.primary_key.is_empty() {
        String::new()
    } else {
        format!(
            " ORDER BY {}",
            plan.primary_key
                .iter()
                .map(|column| quote_ident(source_backend, column))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let sql = format!(
        "SELECT {select_columns} FROM {}{order_by} LIMIT {limit} OFFSET {offset}",
        quote_ident(source_backend, &plan.name),
    );
    let rows = source
        .query_all_raw(Statement::from_string(source_backend, sql))
        .await
        .map_aster_err(migration_database_error)?;

    rows.into_iter()
        .map(|row| decode_row_values(&row, plan, target_type_hints))
        .collect()
}

async fn prepare_mysql_batch<C: ConnectionTrait>(target: &C) -> Result<()> {
    // NUMBER counts stored conditions, so retain at least the first warning
    // even when the server default is max_error_count=0.
    target
        .execute_sql("SET SESSION max_error_count=65535")
        .await
        .map_aster_err(migration_database_error)?;
    target.execute_sql("SET SESSION sql_mode = CONCAT_WS(',', @@SESSION.sql_mode, 'STRICT_ALL_TABLES', 'NO_AUTO_VALUE_ON_ZERO')").await.map_aster_err(migration_database_error)?;
    Ok(())
}

async fn insert_batch<C>(
    target: &C,
    plan: &TablePlan,
    rows: &[Vec<Value>],
    hints: &BTreeMap<String, BindingKind>,
) -> Result<()>
where
    C: ConnectionTrait,
{
    if rows.is_empty() {
        return Ok(());
    }

    // Keep each statement within the backend's bind limit. All chunks still
    // share the caller's transaction and its atomic checkpoint update.
    let rows_per_insert = insert_row_limit(target.get_database_backend(), plan.columns.len())?;
    for rows in rows.chunks(rows_per_insert) {
        if target.get_database_backend() == DbBackend::MySql {
            validate_mysql_json_batch(target, plan, rows, hints).await?;
        }
        if target.get_database_backend() == DbBackend::Postgres {
            validate_postgres_jsonb_batch(plan, rows, hints)?;
        }
        let mut insert = Query::insert();
        insert.into_table(Alias::new(plan.name.as_str()));
        insert.columns(
            plan.columns
                .iter()
                .map(|column| Alias::new(column.name.as_str())),
        );
        for values in rows {
            insert
                .values(
                    values
                        .iter()
                        .cloned()
                        .zip(plan.columns.iter())
                        .map(|(value, column)| {
                            let expr = Expr::val(value);
                            if matches!(hints.get(&column.name), Some(BindingKind::Json)) {
                                match target.get_database_backend() {
                                    DbBackend::Postgres | DbBackend::MySql => {
                                        expr.cast_as(Alias::new("json"))
                                    }
                                    DbBackend::Sqlite | _ => expr,
                                }
                            } else if matches!(hints.get(&column.name), Some(BindingKind::Jsonb)) {
                                expr.cast_as(Alias::new("jsonb"))
                            } else {
                                expr
                            }
                        }),
                )
                .map_aster_err(migration_database_error)?;
        }

        target.execute(&insert).await.map_err(|_| {
            AsterError::database_operation(format!(
                "failed to insert batch into '{}' (database details redacted)",
                plan.name
            ))
        })?;
        if target.get_database_backend() == DbBackend::MySql {
            // warning_count/SHOW WARNINGS cannot use MySQL's prepared protocol.
            // Capture diagnostics through the text protocol before another SQL
            // statement can replace the insert's diagnostic area. The command line
            // keeps no database metrics, so there is no recorder to give it.
            target
                .execute_unprepared_sql(
                    "GET DIAGNOSTICS @aster_migration_warning_count = NUMBER",
                    None,
                )
                .await
                .map_aster_err(migration_database_error)?;
            if scalar_i64(
                target,
                DbBackend::MySql,
                "SELECT CAST(@aster_migration_warning_count AS SIGNED)",
            )
            .await?
                > 0
            {
                return Err(AsterError::database_operation(
                    "MySQL reported warnings while copying a batch; refusing a potentially lossy write",
                ));
            }
        }
    }
    Ok(())
}

const JSON_VALIDATION_CELLS: usize = 128;
const JSON_VALIDATION_BYTES: usize = 1_048_576;

fn validate_postgres_jsonb_batch(
    plan: &TablePlan,
    rows: &[Vec<Value>],
    hints: &BTreeMap<String, BindingKind>,
) -> Result<()> {
    for row in rows {
        for (column, value) in plan.columns.iter().zip(row) {
            if !matches!(hints.get(&column.name), Some(BindingKind::Jsonb)) {
                continue;
            }
            if let Value::String(Some(raw)) = value {
                json_values_equal(raw, raw, 0).map_err(|error| {
                    AsterError::validation_error(format!(
                        "cannot preserve {}.{} as PostgreSQL jsonb: {}",
                        plan.name,
                        column.name,
                        error.message()
                    ))
                })?;
            }
        }
    }
    Ok(())
}

async fn validate_mysql_json_batch<C: ConnectionTrait>(
    target: &C,
    plan: &TablePlan,
    rows: &[Vec<Value>],
    hints: &BTreeMap<String, BindingKind>,
) -> Result<()> {
    let cells = rows
        .iter()
        .flat_map(|row| plan.columns.iter().zip(row))
        .filter_map(|(column, value)| match (hints.get(&column.name), value) {
            (Some(BindingKind::Json | BindingKind::Jsonb), Value::String(Some(raw))) => {
                Some((column, raw))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut start = 0;
    while start < cells.len() {
        let mut end = start;
        let mut bytes = 0_usize;
        for (offset_in_batch, (_, raw)) in cells
            .iter()
            .skip(start)
            .take(JSON_VALIDATION_CELLS)
            .enumerate()
        {
            if offset_in_batch > 0 && bytes.saturating_add(raw.len()) > JSON_VALIDATION_BYTES {
                break;
            }
            bytes = bytes.saturating_add(raw.len());
            end = start.saturating_add(offset_in_batch).saturating_add(1);
        }
        let batch = cells.get(start..end).ok_or_else(|| {
            AsterError::database_operation("JSON validation batch window out of range")
        })?;
        let sql = (0..batch.len()).map(|index| format!(
            "SELECT CAST({index} AS SIGNED) AS input_index, CAST(CAST(? AS JSON) AS CHAR) AS converted"
        )).collect::<Vec<_>>().join(" UNION ALL ");
        let results = target
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::MySql,
                sql,
                batch
                    .iter()
                    .map(|(_, raw)| Value::from((*raw).clone()))
                    .collect::<Vec<_>>(),
            ))
            .await
            .map_aster_err(migration_database_error)?;
        if results.len() != batch.len() {
            return Err(AsterError::database_operation(
                "incomplete MySQL JSON conversion results",
            ));
        }
        let mut seen = vec![false; batch.len()];
        for row in results {
            let index = i64_to_usize(
                row.try_get::<i64>("", "input_index")
                    .map_aster_err(migration_database_error)?,
                "JSON conversion input index",
            )?;
            let Some((column, raw)) = batch.get(index) else {
                return Err(AsterError::database_operation(
                    "unexpected MySQL JSON conversion index",
                ));
            };
            let Some(seen_slot) = seen.get_mut(index) else {
                return Err(AsterError::database_operation(
                    "unexpected MySQL JSON conversion index",
                ));
            };
            if *seen_slot {
                return Err(AsterError::database_operation(
                    "duplicate MySQL JSON conversion index",
                ));
            }
            *seen_slot = true;
            let stored: String = row
                .try_get("", "converted")
                .map_aster_err(migration_database_error)?;
            if !json_values_equal(raw, &stored, 0)? {
                return Err(AsterError::database_operation(format!(
                    "failed to convert {}.{}: MySQL JSON conversion would change the value (value redacted)",
                    plan.name, column.name
                )));
            }
        }
        start = end;
    }
    Ok(())
}

// Compare JSON semantics without routing numbers through serde_json::Value/f64.
// MySQL may change object order and numeric notation while preserving the value.
fn json_values_equal(left: &str, right: &str, depth: usize) -> Result<bool> {
    use serde_json::value::RawValue;
    let invalid =
        |_| AsterError::database_operation("invalid JSON conversion result (value redacted)");
    if depth > 128 {
        return Err(AsterError::validation_error(
            "JSON nesting exceeds migration limit",
        ));
    }
    let (left, right) = (left.trim(), right.trim());
    Ok(match (left.as_bytes().first(), right.as_bytes().first()) {
        (Some(b'{'), Some(b'{')) => {
            let left = unique_json_object(left)?;
            let right = unique_json_object(right)?;
            if left.len() != right.len() {
                return Ok(false);
            }
            for (key, value) in left {
                let Some(other) = right.get(&key) else {
                    return Ok(false);
                };
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "depth is capped at 128 on entry, so depth + 1 cannot overflow."
                )]
                let child_depth = depth + 1;
                if !json_values_equal(value.get(), other.get(), child_depth)? {
                    return Ok(false);
                }
            }
            true
        }
        (Some(b'['), Some(b'[')) => {
            let left: Vec<Box<RawValue>> = serde_json::from_str(left).map_err(invalid)?;
            let right: Vec<Box<RawValue>> = serde_json::from_str(right).map_err(invalid)?;
            if left.len() != right.len() {
                return Ok(false);
            }
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "depth is capped at 128 on entry, so depth + 1 cannot overflow."
            )]
            let child_depth = depth + 1;
            for (value, other) in left.iter().zip(&right) {
                if !json_values_equal(value.get(), other.get(), child_depth)? {
                    return Ok(false);
                }
            }
            true
        }
        (Some(b'"'), Some(b'"')) => {
            serde_json::from_str::<String>(left).map_err(invalid)?
                == serde_json::from_str::<String>(right).map_err(invalid)?
        }
        (Some(b'-' | b'0'..=b'9'), Some(b'-' | b'0'..=b'9')) => {
            normalized_json_number(left)? == normalized_json_number(right)?
        }
        _ => left == right,
    })
}

fn unique_json_object(raw: &str) -> Result<BTreeMap<String, Box<serde_json::value::RawValue>>> {
    use serde::de::{Error, MapAccess, Visitor};
    struct UniqueObject;
    impl<'de> Visitor<'de> for UniqueObject {
        type Value = BTreeMap<String, Box<serde_json::value::RawValue>>;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON object without duplicate members")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((key, value)) =
                map.next_entry::<String, Box<serde_json::value::RawValue>>()?
            {
                if values.insert(key, value).is_some() {
                    return Err(A::Error::custom("duplicate JSON member"));
                }
            }
            Ok(values)
        }
    }
    serde::de::Deserializer::deserialize_map(
        &mut serde_json::Deserializer::from_str(raw),
        UniqueObject,
    )
    .map_err(|_| {
        AsterError::validation_error(
            "JSON conversion cannot preserve duplicate object members (value redacted)",
        )
    })
}

fn normalized_json_number(raw: &str) -> Result<(bool, String, i64)> {
    let invalid = || {
        AsterError::validation_error(
            "JSON numeric exponent exceeds migration range (value redacted)",
        )
    };
    let negative = raw.starts_with('-');
    let raw = raw.trim_start_matches('-');
    let (mantissa, exponent) = raw.split_once(['e', 'E']).unwrap_or((raw, "0"));
    let exponent: i64 = exponent.parse().map_err(|_| invalid())?;
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{integer}{fraction}");
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Ok((false, "0".into(), 0));
    }
    let significant = digits.trim_end_matches('0');
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "trim_end_matches only removes characters, so significant.len() <= digits.len()."
    )]
    let trailing_zeros = digits.len() - significant.len();
    let exponent = exponent
        .checked_sub(usize_to_i64(fraction.len(), "JSON fraction length")?)
        .and_then(|value| value.checked_add(i64::try_from(trailing_zeros).ok()?))
        .ok_or_else(invalid)?;
    Ok((negative, significant.into(), exponent))
}

fn insert_row_limit(backend: DbBackend, columns: usize) -> Result<usize> {
    let max_parameters = match backend {
        DbBackend::Sqlite => 32_766,
        DbBackend::Postgres | DbBackend::MySql => 65_535,
        _ => return Err(AsterError::validation_error("unsupported insert backend")),
    };
    if columns == 0 || columns > max_parameters {
        return Err(AsterError::validation_error(
            "table exceeds the database parameter limit",
        ));
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "columns == 0 is rejected above, so the division cannot divide by zero."
    )]
    Ok(max_parameters / columns)
}

fn fail_after_batches() -> Result<Option<i64>> {
    if std::env::var_os(FAIL_AFTER_BATCHES_ENV).is_none() {
        return Ok(None);
    }
    Ok(Some(parse_positive_i64_env(FAIL_AFTER_BATCHES_ENV, 0)?))
}

fn parse_positive_i64_env(name: &str, default_value: i64) -> Result<i64> {
    let Some(raw) = std::env::var_os(name) else {
        return Ok(default_value);
    };
    let raw = raw.to_string_lossy();
    let value = raw.parse::<i64>().map_err(|_| {
        AsterError::validation_error(format!("environment variable {name} must be an integer"))
    })?;
    if value <= 0 {
        return Err(AsterError::validation_error(format!(
            "environment variable {name} must be greater than zero"
        )));
    }
    Ok(value)
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mysql_json_validation_batches_queries_and_matches_results_by_input_index() {
        let plan = TablePlan {
            name: "fixture".into(),
            columns: vec![super::super::super::model::ColumnSchema {
                name: "options".into(),
                raw_type: "json".into(),
                pk_order: 0,
                binding_kind: BindingKind::Json,
            }],
            primary_key: vec![],
            source_rows: 130,
            sequence_reset: false,
        };
        let rows: Vec<_> = (0..130)
            .map(|id| vec![Value::from(format!("{{\"n\":{id}}}"))])
            .collect();
        let result = |start, size| {
            (0..size)
                .rev()
                .map(|index| {
                    BTreeMap::from([
                        ("input_index", Value::from(index)),
                        (
                            "converted",
                            Value::from(format!("{{\"n\":{}}}", start + index)),
                        ),
                    ])
                })
                .collect::<Vec<_>>()
        };
        let db = sea_orm::MockDatabase::new(DbBackend::MySql)
            .append_query_results([result(0_i64, 128_i64), result(128_i64, 2_i64)])
            .into_connection();
        let hints = BTreeMap::from([("options".into(), BindingKind::Json)]);
        validate_mysql_json_batch(&db, &plan, &rows, &hints)
            .await
            .unwrap();
        let queries = db.into_transaction_log();
        assert_eq!(
            queries.len(),
            2,
            "130 cells need two bounded queries, not 130"
        );

        let oversized = format!("\"{}\"", "a".repeat(JSON_VALIDATION_BYTES));
        let rows = vec![
            vec![Value::from(oversized.clone())],
            vec![Value::from("42")],
        ];
        let result = |value: String| {
            vec![BTreeMap::from([
                ("input_index", Value::from(0_i64)),
                ("converted", Value::from(value)),
            ])]
        };
        let db = sea_orm::MockDatabase::new(DbBackend::MySql)
            .append_query_results([result(oversized), result("42".into())])
            .into_connection();
        validate_mysql_json_batch(&db, &plan, &rows, &hints)
            .await
            .unwrap();
        assert_eq!(
            db.into_transaction_log().len(),
            2,
            "large cells split the query payload"
        );
    }

    #[test]
    fn json_comparison_preserves_exact_numbers_and_object_semantics() {
        for (left, right) in [
            (
                r#"{"n":100.00,"list":[0.1,1e3],"s":"\u0061"}"#,
                r#"{"s":"a","list":[0.1,1000],"n":1e2}"#,
            ),
            ("-0.0", "0"),
            (
                r#"{"$serde_json::private::Number":"1.0"}"#,
                r#"{"$serde_json::private::Number":"1.0"}"#,
            ),
        ] {
            assert!(json_values_equal(left, right, 0).unwrap());
        }
        for (left, right) in [
            ("18446744073709551617", "1.8446744073709552e19"),
            ("9007199254740993", "9007199254740992"),
            ("0.1234567890123456789", "0.12345678901234568"),
            (r#"{"n":1}"#, r#"{"n":"1"}"#),
            ("[1,2]", "[2,1]"),
        ] {
            assert!(!json_values_equal(left, right, 0).unwrap());
        }
    }

    #[test]
    fn json_comparison_rejects_duplicate_keys_at_any_depth() {
        for raw in [r#"{"n":1,"n":2}"#, r#"{"nested":[{"n":1,"n":2}]}"#] {
            assert!(
                json_values_equal(raw, raw, 0)
                    .unwrap_err()
                    .message()
                    .contains("duplicate object members")
            );
        }
    }

    #[tokio::test]
    async fn mysql_zero_diagnostic_capacity_cannot_hide_warning_only_truncation() {
        let suite = aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil");
        let container = aster_forge_test::mysql::MysqlTestContainer::start(&suite).await;
        let mut options = sea_orm::ConnectOptions::new(container.root_url());
        options.max_connections(1).min_connections(1);
        let db = sea_orm::Database::connect(options).await.unwrap();
        db.execute_unprepared_sql(
            "CREATE TEMPORARY TABLE migration_warning_fixture (value VARCHAR(2))",
            None,
        )
        .await
        .unwrap();
        let txn = aster_forge_db::transaction::begin_write(&db).await.unwrap();
        txn.execute_unprepared_sql("SET SESSION max_error_count=0", None)
            .await
            .unwrap();
        prepare_mysql_batch(&txn).await.unwrap();
        let plan = TablePlan {
            name: "migration_warning_fixture".into(),
            columns: vec![super::super::super::model::ColumnSchema {
                name: "value".into(),
                raw_type: "varchar(2)".into(),
                pk_order: 0,
                binding_kind: BindingKind::String,
            }],
            primary_key: vec![],
            source_rows: 1,
            sequence_reset: false,
        };
        let error = insert_batch(&txn, &plan, &[vec![Value::from("a   ")]], &BTreeMap::new())
            .await
            .unwrap_err();
        assert!(error.message().contains("MySQL reported warnings"));
        txn.rollback().await.unwrap();
        assert_eq!(
            scalar_i64(
                &db,
                DbBackend::MySql,
                "SELECT COUNT(*) FROM migration_warning_fixture"
            )
            .await
            .unwrap(),
            0
        );
        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn split_inserts_respect_bind_limits_and_rollback_together() {
        assert_eq!(
            insert_row_limit(DbBackend::Postgres, 27).unwrap(),
            65_535 / 27
        );
        assert!(insert_row_limit(DbBackend::Sqlite, 0).is_err());
        let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
        db.execute_unprepared_sql("CREATE TABLE fixture (id BIGINT PRIMARY KEY)", None)
            .await
            .unwrap();
        let plan = TablePlan {
            name: "fixture".into(),
            columns: vec![super::super::super::model::ColumnSchema {
                name: "id".into(),
                raw_type: "bigint".into(),
                pk_order: 1,
                binding_kind: BindingKind::Int64,
            }],
            primary_key: vec!["id".into()],
            source_rows: 40_000,
            sequence_reset: false,
        };
        let mut rows: Vec<_> = (0_i64..40_000).map(|id| vec![Value::from(id)]).collect();
        let transaction = aster_forge_db::transaction::begin_write(&db).await.unwrap();
        insert_batch(&transaction, &plan, &rows, &BTreeMap::new())
            .await
            .unwrap();
        aster_forge_db::transaction::commit(transaction)
            .await
            .unwrap();
        assert_eq!(
            scalar_i64(&db, DbBackend::Sqlite, "SELECT COUNT(*) FROM fixture")
                .await
                .unwrap(),
            40_000
        );
        db.execute_unprepared_sql("DELETE FROM fixture", None)
            .await
            .unwrap();
        rows[39_999] = rows[0].clone();
        let transaction = aster_forge_db::transaction::begin_write(&db).await.unwrap();
        assert!(
            insert_batch(&transaction, &plan, &rows, &BTreeMap::new())
                .await
                .is_err()
        );
        transaction.rollback().await.unwrap();
        assert_eq!(
            scalar_i64(&db, DbBackend::Sqlite, "SELECT COUNT(*) FROM fixture")
                .await
                .unwrap(),
            0
        );
    }
}
