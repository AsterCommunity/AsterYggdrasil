//! `database-migrate` 的 schema 发现与迁移计划构建。
//!
//! 这里负责连接数据库、识别后端、校验源库表集合，并把源表元数据整理成
//! 可执行的复制计划。

use std::collections::BTreeMap;

use sea_orm::{ConnectionTrait, DbBackend, Statement};

use crate::cli::common::database::migration_database_error;
use crate::cli::common::database::{backend_name, quote_literal};
use crate::errors::{AsterError, MapAsterErr, Result};

use super::helpers::count_rows;
use super::model::{BindingKind, ColumnSchema, TablePlan};

pub(super) fn validate_backends(
    source_backend: DbBackend,
    target_backend: DbBackend,
) -> Result<()> {
    for (role, backend) in [("source", source_backend), ("target", target_backend)] {
        if !matches!(
            backend,
            DbBackend::Sqlite | DbBackend::Postgres | DbBackend::MySql
        ) {
            return Err(AsterError::validation_error(format!(
                "{role} backend must be sqlite, postgres, or mysql, got {}",
                backend_name(backend)
            )));
        }
    }

    Ok(())
}

// TODO(AsterForge#866): call aster_forge_db::check_server instead
pub(super) async fn validate_server_version<C: ConnectionTrait>(db: &C) -> Result<()> {
    if db.get_database_backend() != DbBackend::MySql {
        return Ok(());
    }
    let row = db
        .query_one_raw(Statement::from_string(DbBackend::MySql, "SELECT VERSION()"))
        .await
        .map_aster_err(migration_database_error)?
        .ok_or_else(|| AsterError::database_operation("missing database version"))?;
    let version: String = row
        .try_get_by_index(0)
        .map_aster_err(migration_database_error)?;
    let mut parts = version.split('-').next().unwrap_or_default().split('.');
    let parsed = (|| {
        Some((
            parts.next()?.parse::<u32>().ok()?,
            parts.next()?.parse::<u32>().ok()?,
            parts.next()?.parse::<u32>().ok()?,
        ))
    })();
    if version.to_ascii_lowercase().contains("mariadb")
        || parsed.is_none_or(|version| version < (8, 0, 19))
    {
        return Err(AsterError::validation_error(
            "offline migration requires MySQL 8.0.19 or newer, the oldest AsterForge runs on; MariaDB and TiDB are not supported",
        ));
    }
    Ok(())
}

pub(super) async fn load_column_type_rows<C>(
    db: &C,
    backend: DbBackend,
    table_name: &str,
) -> Result<Vec<(String, String)>>
where
    C: ConnectionTrait,
{
    let sql = match backend {
        DbBackend::Sqlite => format!("PRAGMA table_info({})", quote_literal(table_name)),
        DbBackend::Postgres => format!(
            "SELECT column_name, CASE WHEN data_type IN ('timestamp with time zone','timestamp without time zone') THEN udt_name || '(' || COALESCE(datetime_precision,6)::text || ')' ELSE udt_name END \
             FROM information_schema.columns WHERE table_schema=current_schema() AND table_name={} ORDER BY ordinal_position",
            quote_literal(table_name)
        ),
        DbBackend::MySql => format!(
            "SELECT column_name, column_type \
             FROM information_schema.columns \
             WHERE table_schema = DATABASE() AND table_name = {} \
             ORDER BY ordinal_position",
            quote_literal(table_name)
        ),
        _ => {
            return Err(AsterError::validation_error(
                "unsupported database backend for type hints",
            ));
        }
    };

    let rows = db
        .query_all_raw(Statement::from_string(backend, sql))
        .await
        .map_aster_err(migration_database_error)?;

    match backend {
        DbBackend::Sqlite => rows
            .into_iter()
            .map(|row| {
                let name: String = row
                    .try_get("", "name")
                    .map_aster_err(migration_database_error)?;
                let raw_type: String = row
                    .try_get("", "type")
                    .map_aster_err(migration_database_error)?;
                Ok((name, raw_type))
            })
            .collect(),
        _ => rows
            .into_iter()
            .map(|row| {
                let name = row
                    .try_get_by_index::<String>(0)
                    .map_aster_err(migration_database_error)?;
                let raw_type = row
                    .try_get_by_index::<String>(1)
                    .map_aster_err(migration_database_error)?;
                Ok((name, raw_type))
            })
            .collect(),
    }
}

pub(super) fn binding_kind_from_raw_type(backend: DbBackend, raw_type: &str) -> BindingKind {
    let normalized = raw_type.to_ascii_lowercase();
    match backend {
        DbBackend::Postgres => {
            if normalized == "bool" {
                BindingKind::Bool
            } else if normalized == "int8" {
                BindingKind::Int64
            } else if matches!(normalized.as_str(), "int2" | "int4") {
                BindingKind::Int32
            } else if normalized == "float4" {
                BindingKind::Float32
            } else if normalized == "float8" || normalized == "numeric" {
                BindingKind::Float64
            } else if normalized == "bytea" {
                BindingKind::Bytes
            } else if normalized == "jsonb" {
                BindingKind::Jsonb
            } else if normalized == "json" {
                BindingKind::Json
            } else if normalized.contains("timestamp") || normalized == "timestamptz" {
                BindingKind::TimestampWithTimeZone
            } else {
                BindingKind::String
            }
        }
        DbBackend::MySql => {
            if normalized.starts_with("tinyint(1)") || normalized == "boolean" {
                BindingKind::Bool
            } else if normalized.starts_with("bigint") {
                BindingKind::Int64
            } else if normalized.contains("int") {
                BindingKind::Int32
            } else if normalized.starts_with("float") {
                BindingKind::Float32
            } else if normalized.contains("double") || normalized.contains("decimal") {
                BindingKind::Float64
            } else if normalized.contains("blob") || normalized.contains("binary") {
                BindingKind::Bytes
            } else if normalized == "json" {
                BindingKind::Json
            } else if normalized.contains("timestamp") || normalized.contains("datetime") {
                BindingKind::TimestampWithTimeZone
            } else {
                BindingKind::String
            }
        }
        DbBackend::Sqlite => {
            if normalized.contains("bool") {
                BindingKind::Bool
            } else if normalized.contains("json") {
                BindingKind::Json
            } else if normalized.contains("timestamp") || normalized.contains("datetime") {
                BindingKind::TimestampWithTimeZone
            } else if normalized.contains("blob") {
                BindingKind::Bytes
            } else if normalized.contains("double")
                || normalized.contains("float")
                || normalized.contains("real")
                || normalized.contains("decimal")
            {
                BindingKind::Float64
            } else if normalized.contains("int") {
                BindingKind::Int64
            } else {
                BindingKind::String
            }
        }
        _ => BindingKind::String,
    }
}

pub(super) async fn load_table_plan<C>(
    db: &C,
    backend: DbBackend,
    table_name: &str,
) -> Result<TablePlan>
where
    C: ConnectionTrait,
{
    let columns = match backend {
        DbBackend::Sqlite => load_sqlite_columns(db, table_name).await?,
        DbBackend::Postgres => load_postgres_columns(db, table_name).await?,
        DbBackend::MySql => load_mysql_columns(db, table_name).await?,
        _ => {
            return Err(AsterError::validation_error(
                "unsupported source backend for schema inspection",
            ));
        }
    };

    if columns.is_empty() {
        return Err(AsterError::validation_error(format!(
            "source table '{}' has no columns",
            table_name
        )));
    }

    let mut primary_key_pairs: Vec<(i32, String)> = columns
        .iter()
        .filter(|column| column.pk_order > 0)
        .map(|column| (column.pk_order, column.name.clone()))
        .collect();
    primary_key_pairs.sort_by_key(|(pk_order, _)| *pk_order);
    let primary_key = primary_key_pairs
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>();
    let source_rows = count_rows(db, backend, table_name).await?;
    let sequence_reset = columns.iter().any(|column| {
        column.name == "id" && column.pk_order == 1 && binding_kind_is_integer(column.binding_kind)
    });

    Ok(TablePlan {
        name: table_name.to_string(),
        columns,
        primary_key,
        source_rows,
        sequence_reset,
    })
}

async fn load_sqlite_columns<C>(db: &C, table_name: &str) -> Result<Vec<ColumnSchema>>
where
    C: ConnectionTrait,
{
    let sql = format!("PRAGMA table_info({})", quote_literal(table_name));
    let rows = db
        .query_all_raw(Statement::from_string(DbBackend::Sqlite, sql))
        .await
        .map_aster_err(migration_database_error)?;

    rows.into_iter()
        .map(|row| {
            let name: String = row
                .try_get("", "name")
                .map_aster_err(migration_database_error)?;
            let raw_type: String = row
                .try_get("", "type")
                .map_aster_err(migration_database_error)?;
            let pk_order: i32 = row
                .try_get("", "pk")
                .map_aster_err(migration_database_error)?;
            Ok(ColumnSchema {
                name,
                binding_kind: binding_kind_from_raw_type(DbBackend::Sqlite, &raw_type),
                raw_type,
                pk_order,
            })
        })
        .collect()
}

async fn load_postgres_columns<C>(db: &C, table_name: &str) -> Result<Vec<ColumnSchema>>
where
    C: ConnectionTrait,
{
    let sql = format!(
        "SELECT column_name, udt_name \
         FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = {} AND is_generated = 'NEVER' \
         ORDER BY ordinal_position",
        quote_literal(table_name)
    );
    let pk_lookup = load_primary_key_lookup(
        db,
        DbBackend::Postgres,
        &format!(
            "SELECT a.attname, keys.position::integer FROM pg_index idx \
             JOIN pg_class t ON t.oid=idx.indrelid \
             JOIN pg_namespace ns ON ns.oid=t.relnamespace \
             JOIN LATERAL unnest(idx.indkey) WITH ORDINALITY AS keys(attnum,position) ON TRUE \
             JOIN pg_attribute a ON a.attrelid=t.oid AND a.attnum=keys.attnum \
             WHERE idx.indisprimary AND idx.indisvalid AND ns.nspname=current_schema() AND t.relname={} \
             AND keys.position <= idx.indnkeyatts ORDER BY keys.position",
            quote_literal(table_name)
        ),
    )
    .await?;

    let rows = db
        .query_all_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .map_aster_err(migration_database_error)?;

    rows.into_iter()
        .map(|row| {
            let name = row
                .try_get_by_index::<String>(0)
                .map_aster_err(migration_database_error)?;
            let raw_type = row
                .try_get_by_index::<String>(1)
                .map_aster_err(migration_database_error)?;
            Ok(ColumnSchema {
                pk_order: *pk_lookup.get(&name).unwrap_or(&0),
                binding_kind: binding_kind_from_raw_type(DbBackend::Postgres, &raw_type),
                name,
                raw_type,
            })
        })
        .collect()
}

async fn load_mysql_columns<C>(db: &C, table_name: &str) -> Result<Vec<ColumnSchema>>
where
    C: ConnectionTrait,
{
    let sql = format!(
        "SELECT column_name, column_type, generation_expression \
         FROM information_schema.columns \
         WHERE table_schema = DATABASE() AND table_name = {} \
         ORDER BY ordinal_position",
        quote_literal(table_name)
    );
    let pk_lookup = load_primary_key_lookup(
        db,
        DbBackend::MySql,
        &format!(
            "SELECT column_name, ordinal_position \
             FROM information_schema.key_column_usage \
             WHERE table_schema = DATABASE() \
               AND table_name = {} \
               AND constraint_name = 'PRIMARY' \
             ORDER BY ordinal_position",
            quote_literal(table_name)
        ),
    )
    .await?;

    let rows = db
        .query_all_raw(Statement::from_string(DbBackend::MySql, sql))
        .await
        .map_aster_err(migration_database_error)?;

    let mut columns = Vec::with_capacity(rows.len());
    for row in rows {
        let name = row
            .try_get_by_index::<String>(0)
            .map_aster_err(migration_database_error)?;
        let raw_type = row
            .try_get_by_index::<String>(1)
            .map_aster_err(migration_database_error)?;
        let generation_expression = row
            .try_get_by_index::<Option<String>>(2)
            .map_aster_err(migration_database_error)?;
        if mysql_column_is_database_generated(generation_expression.as_deref()) {
            continue;
        }
        columns.push(ColumnSchema {
            pk_order: *pk_lookup.get(&name).unwrap_or(&0),
            binding_kind: binding_kind_from_raw_type(DbBackend::MySql, &raw_type),
            name,
            raw_type,
        });
    }
    Ok(columns)
}

fn mysql_column_is_database_generated(generation_expression: Option<&str>) -> bool {
    generation_expression.is_some_and(|expression| !expression.is_empty())
}

async fn load_primary_key_lookup<C>(
    db: &C,
    backend: DbBackend,
    sql: &str,
) -> Result<BTreeMap<String, i32>>
where
    C: ConnectionTrait,
{
    let rows = db
        .query_all_raw(Statement::from_string(backend, sql))
        .await
        .map_aster_err(migration_database_error)?;
    let mut lookup = BTreeMap::new();
    for row in rows {
        let column_name = row
            .try_get_by_index::<String>(0)
            .map_aster_err(migration_database_error)?;
        let ordinal = if let Ok(value) = row.try_get_by_index::<i32>(1) {
            value
        } else if let Ok(value) = row.try_get_by_index::<u32>(1) {
            i32::try_from(value).map_err(|_| {
                AsterError::database_operation(format!(
                    "primary key ordinal position {value} does not fit into i32"
                ))
            })?
        } else {
            return Err(AsterError::database_operation(
                "failed to decode primary key ordinal position".to_string(),
            ));
        };
        lookup.insert(column_name, ordinal);
    }
    Ok(lookup)
}

fn binding_kind_is_integer(kind: BindingKind) -> bool {
    matches!(kind, BindingKind::Int32 | BindingKind::Int64)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use sea_orm::{DbBackend, MockDatabase, Value};

    use super::{load_mysql_columns, mysql_column_is_database_generated, validate_server_version};

    #[tokio::test]
    async fn server_version_preflight_rejects_mariadb_and_old_mysql() {
        for (version, supported) in [
            ("11.4.0-MariaDB", false),
            ("5.7.44", false),
            ("8.0.13", false),
            ("8.0.18", false),
            ("8.0.19", true),
            ("8.0.11-TiDB-v7.5.0", false),
            ("8.0.40-commercial", true),
            ("8.4.0", true),
            ("9.0.0", true),
            ("unknown", false),
        ] {
            let db = MockDatabase::new(DbBackend::MySql)
                .append_query_results([vec![BTreeMap::from([("version", Value::from(version))])]])
                .into_connection();
            assert_eq!(validate_server_version(&db).await.is_ok(), supported);
        }
    }

    #[test]
    fn mysql_copy_plan_excludes_database_generated_columns_only() {
        assert!(!mysql_column_is_database_generated(None));
        assert!(!mysql_column_is_database_generated(Some("")));
        assert!(mysql_column_is_database_generated(Some("`namespace`")));
        assert!(mysql_column_is_database_generated(Some("(`name`)")));
    }

    #[tokio::test]
    async fn mysql_schema_reader_accepts_mariadb_null_generation_expressions() {
        let ordinary_null = BTreeMap::from([
            ("column_name", Value::from("id")),
            ("column_type", Value::from("bigint(20)")),
            ("generation_expression", Value::String(None)),
        ]);
        let ordinary_empty = BTreeMap::from([
            ("column_name", Value::from("namespace")),
            ("column_type", Value::from("varchar(256)")),
            ("generation_expression", Value::from("")),
        ]);
        let generated = BTreeMap::from([
            ("column_name", Value::from("namespace_case_key")),
            ("column_type", Value::from("varchar(256)")),
            ("generation_expression", Value::from("`namespace`")),
        ]);
        let db = MockDatabase::new(DbBackend::MySql)
            .append_query_results([
                Vec::<BTreeMap<&str, Value>>::new(),
                vec![ordinary_null, ordinary_empty, generated],
            ])
            .into_connection();

        let columns = load_mysql_columns(&db, "fixture_records")
            .await
            .expect("MariaDB NULL generation metadata should remain readable");

        assert_eq!(
            columns
                .iter()
                .map(|column| column.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "namespace"]
        );
    }
}
