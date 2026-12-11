//! Foreign keys as the catalogs report them, and their violation counts on the target.

use std::collections::BTreeMap;

use sea_orm::{ConnectionTrait, DbBackend, Statement};

use crate::cli::common::database::migration_database_error;
use crate::cli::common::database::{quote_ident, quote_literal, scalar_i64};
use crate::errors::{AsterError, MapAsterErr, Result};

use super::super::model::TablePlan;
use super::super::plan::copy_table_order;

#[derive(Debug)]
pub(super) struct ForeignKey {
    pub(super) table: String,
    pub(super) name: String,
    pub(super) columns: Vec<String>,
    pub(super) referenced_table: String,
    pub(super) referenced_columns: Vec<String>,
    pub(super) on_delete_columns: Vec<String>,
    pub(super) on_delete: ForeignKeyAction,
    pub(super) on_update: ForeignKeyAction,
}

impl ForeignKey {
    /// Whether this target key is the source's `expected` key: the same columns, parent and
    /// actions, where the actions compare as [`ForeignKeyAction::kept_by`] says.
    pub(super) fn matches(
        &self,
        expected: &Self,
        source_backend: DbBackend,
        target_backend: DbBackend,
    ) -> bool {
        self.table == expected.table
            && self.columns == expected.columns
            && self.referenced_table == expected.referenced_table
            && self.referenced_columns == expected.referenced_columns
            && self.on_delete_columns == expected.on_delete_columns
            && expected
                .on_delete
                .kept_by(self.on_delete, source_backend, target_backend)
            && expected
                .on_update
                .kept_by(self.on_update, source_backend, target_backend)
    }
}

/// A referential action, as the catalogs name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ForeignKeyAction {
    NoAction,
    Restrict,
    Cascade,
    SetNull,
    SetDefault,
}

impl ForeignKeyAction {
    /// Reads a PostgreSQL `pg_constraint` action code or a MySQL/SQLite action name.
    fn parse(action: &str) -> Result<Self> {
        Ok(match action.to_ascii_uppercase().as_str() {
            "A" | "NO ACTION" => Self::NoAction,
            "R" | "RESTRICT" => Self::Restrict,
            "C" | "CASCADE" => Self::Cascade,
            "N" | "SET NULL" => Self::SetNull,
            "D" | "SET DEFAULT" => Self::SetDefault,
            _ => {
                return Err(AsterError::validation_error(
                    "unsupported foreign key action",
                ));
            }
        })
    }

    /// Whether a target key declaring `target` keeps what a source key declaring `self`
    /// enforced.
    ///
    /// PostgreSQL and SQLite check RESTRICT at once and NO ACTION at the end of the statement,
    /// so between them the two stay distinct. MySQL has one action for both and reports
    /// whichever was declared, so when either side is MySQL the pair is the same action.
    pub(super) fn kept_by(
        self,
        target: Self,
        source_backend: DbBackend,
        target_backend: DbBackend,
    ) -> bool {
        self == target
            || ((source_backend == DbBackend::MySql || target_backend == DbBackend::MySql)
                && matches!(
                    (self, target),
                    (Self::Restrict, Self::NoAction) | (Self::NoAction, Self::Restrict)
                ))
    }
}

pub(super) async fn load_foreign_keys<C>(
    db: &C,
    backend: DbBackend,
    plans: &[TablePlan],
) -> Result<Vec<ForeignKey>>
where
    C: ConnectionTrait,
{
    let table_filter = copy_table_order()?
        .iter()
        .map(|table| quote_literal(table))
        .collect::<Vec<_>>()
        .join(", ");
    let rows: Vec<ForeignKey> = match backend {
        DbBackend::Postgres => {
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM pg_constraint con JOIN pg_class child ON child.oid=con.conrelid JOIN pg_namespace ns ON ns.oid=child.relnamespace WHERE con.contype='f' AND ns.nspname=current_schema() AND child.relname IN ({table_filter}) AND (con.confmatchtype <> 's' OR con.condeferrable)")).await? > 0 {
                return Err(AsterError::validation_error("non-SIMPLE or deferrable foreign keys are unsupported by migration verification"));
            }
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM pg_constraint con JOIN pg_class child ON child.oid=con.conrelid JOIN pg_namespace ns ON ns.oid=child.relnamespace JOIN pg_class parent ON parent.oid=con.confrelid JOIN pg_namespace pns ON pns.oid=parent.relnamespace WHERE con.contype='f' AND ns.nspname=current_schema() AND pns.nspname<>current_schema() AND child.relname IN ({table_filter})")).await? > 0 {
                return Err(AsterError::validation_error("cross-schema foreign keys are unsupported by migration verification"));
            }
            let sql = format!(
                "SELECT child.relname, con.conname, ca.attname, parent.relname, pa.attname, con.confdeltype::text, con.confupdtype::text, CASE WHEN con.confdeltype IN ('n','d') THEN COALESCE(NULLIF(to_jsonb(con)->'confdelsetcols', 'null'::jsonb) @> to_jsonb(ARRAY[ca.attnum]), true) ELSE false END \
                 FROM pg_constraint con \
                 JOIN pg_class child ON child.oid=con.conrelid \
                 JOIN pg_namespace ns ON ns.oid=child.relnamespace \
                 JOIN pg_class parent ON parent.oid=con.confrelid \
                 JOIN pg_namespace pns ON pns.oid=parent.relnamespace \
                 JOIN LATERAL unnest(con.conkey, con.confkey) WITH ORDINALITY AS keys(child_key,parent_key,position) ON TRUE \
                 JOIN pg_attribute ca ON ca.attrelid=child.oid AND ca.attnum=keys.child_key \
                 JOIN pg_attribute pa ON pa.attrelid=parent.oid AND pa.attnum=keys.parent_key \
                 WHERE con.contype='f' AND ns.nspname=current_schema() AND pns.nspname=current_schema() \
                 AND child.relname IN ({table_filter}) ORDER BY child.relname, con.conname, keys.position"
            );
            let rows = db
                .query_all_raw(Statement::from_string(backend, sql))
                .await
                .map_aster_err(migration_database_error)?;
            rows.into_iter()
                .map(|row| {
                    Ok(ForeignKey {
                        table: row
                            .try_get_by_index::<String>(0)
                            .map_aster_err(migration_database_error)?,
                        name: row
                            .try_get_by_index::<String>(1)
                            .map_aster_err(migration_database_error)?,
                        columns: vec![
                            row.try_get_by_index::<String>(2)
                                .map_aster_err(migration_database_error)?,
                        ],
                        referenced_table: row
                            .try_get_by_index::<String>(3)
                            .map_aster_err(migration_database_error)?,
                        referenced_columns: vec![
                            row.try_get_by_index::<String>(4)
                                .map_aster_err(migration_database_error)?,
                        ],
                        on_delete_columns: if row
                            .try_get_by_index::<bool>(7)
                            .map_aster_err(migration_database_error)?
                        {
                            vec![
                                row.try_get_by_index::<String>(2)
                                    .map_aster_err(migration_database_error)?,
                            ]
                        } else {
                            vec![]
                        },
                        on_delete: ForeignKeyAction::parse(
                            &row.try_get_by_index::<String>(5)
                                .map_aster_err(migration_database_error)?,
                        )?,
                        on_update: ForeignKeyAction::parse(
                            &row.try_get_by_index::<String>(6)
                                .map_aster_err(migration_database_error)?,
                        )?,
                    })
                })
                .collect()
        }
        DbBackend::MySql => {
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM information_schema.key_column_usage WHERE table_schema=DATABASE() AND table_name IN ({table_filter}) AND referenced_table_schema<>DATABASE()")).await? > 0 {
                return Err(AsterError::validation_error("cross-database foreign keys are unsupported by migration verification"));
            }
            let sql = format!(
                "SELECT k.table_name, k.constraint_name, k.column_name, \
                        k.referenced_table_name, k.referenced_column_name, r.delete_rule, r.update_rule \
                 FROM information_schema.key_column_usage k \
                 JOIN information_schema.referential_constraints r \
                   ON r.constraint_schema=k.constraint_schema AND r.table_name=k.table_name AND r.constraint_name=k.constraint_name \
                 WHERE k.table_schema = DATABASE() \
                   AND k.referenced_table_name IS NOT NULL \
                   AND k.table_name IN ({table_filter}) \
                 ORDER BY k.table_name, k.constraint_name, k.ordinal_position"
            );
            let rows = db
                .query_all_raw(Statement::from_string(backend, sql))
                .await
                .map_aster_err(migration_database_error)?;
            rows.into_iter()
                .map(|row| {
                    Ok(ForeignKey {
                        table: row
                            .try_get_by_index::<String>(0)
                            .map_aster_err(migration_database_error)?,
                        name: row
                            .try_get_by_index::<String>(1)
                            .map_aster_err(migration_database_error)?,
                        columns: vec![
                            row.try_get_by_index::<String>(2)
                                .map_aster_err(migration_database_error)?,
                        ],
                        referenced_table: row
                            .try_get_by_index::<String>(3)
                            .map_aster_err(migration_database_error)?,
                        referenced_columns: vec![
                            row.try_get_by_index::<String>(4)
                                .map_aster_err(migration_database_error)?,
                        ],
                        on_delete_columns: if matches!(
                            row.try_get_by_index::<String>(5)
                                .map_aster_err(migration_database_error)?
                                .as_str(),
                            "SET NULL" | "SET DEFAULT"
                        ) {
                            vec![
                                row.try_get_by_index::<String>(2)
                                    .map_aster_err(migration_database_error)?,
                            ]
                        } else {
                            vec![]
                        },
                        on_delete: ForeignKeyAction::parse(
                            &row.try_get_by_index::<String>(5)
                                .map_aster_err(migration_database_error)?,
                        )?,
                        on_update: ForeignKeyAction::parse(
                            &row.try_get_by_index::<String>(6)
                                .map_aster_err(migration_database_error)?,
                        )?,
                    })
                })
                .collect()
        }
        DbBackend::Sqlite => load_sqlite_foreign_keys(db, plans).await,
        _ => Err(AsterError::validation_error(
            "unsupported database backend for foreign-key verification",
        )),
    }?;
    let mut grouped: BTreeMap<(String, String), ForeignKey> = BTreeMap::new();
    for row in rows {
        let key = (row.table.clone(), row.name.clone());
        if let Some(existing) = grouped.get_mut(&key) {
            if existing.referenced_table != row.referenced_table {
                return Err(AsterError::validation_error(
                    "foreign key metadata is inconsistent",
                ));
            }
            existing.columns.extend(row.columns);
            if existing.on_delete != row.on_delete || existing.on_update != row.on_update {
                return Err(AsterError::validation_error(
                    "foreign key action metadata is inconsistent",
                ));
            }
            existing.referenced_columns.extend(row.referenced_columns);
            existing.on_delete_columns.extend(row.on_delete_columns);
        } else {
            grouped.insert(key, row);
        }
    }
    Ok(grouped
        .into_values()
        .map(|mut key| {
            key.on_delete_columns.sort();
            key
        })
        .collect())
}

async fn load_sqlite_foreign_keys<C>(db: &C, plans: &[TablePlan]) -> Result<Vec<ForeignKey>>
where
    C: ConnectionTrait,
{
    let mut foreign_keys = Vec::new();
    for plan in plans {
        let sql = format!(
            "SELECT * FROM pragma_foreign_key_list({}) ORDER BY id, seq",
            quote_literal(&plan.name)
        );
        let rows = db
            .query_all_raw(Statement::from_string(DbBackend::Sqlite, sql))
            .await
            .map_aster_err(migration_database_error)?;
        for row in rows {
            let id: i64 = row
                .try_get("", "id")
                .map_aster_err(migration_database_error)?;
            let referenced_table: String = row
                .try_get("", "table")
                .map_aster_err(migration_database_error)?;
            let column: String = row
                .try_get("", "from")
                .map_aster_err(migration_database_error)?;
            let explicit_column: Option<String> = row
                .try_get("", "to")
                .map_aster_err(migration_database_error)?;
            let referenced_column = if let Some(column) = explicit_column {
                column
            } else {
                let sequence: i64 = row
                    .try_get("", "seq")
                    .map_aster_err(migration_database_error)?;
                let primary_rows = db
                    .query_all_raw(Statement::from_string(
                        DbBackend::Sqlite,
                        format!(
                            "SELECT name FROM pragma_table_info({}) WHERE pk > 0 ORDER BY pk",
                            quote_literal(&referenced_table)
                        ),
                    ))
                    .await
                    .map_aster_err(migration_database_error)?;
                let child_count = scalar_i64(
                    db,
                    DbBackend::Sqlite,
                    &format!(
                        "SELECT COUNT(*) FROM pragma_foreign_key_list({}) WHERE id={id}",
                        quote_literal(&plan.name)
                    ),
                )
                .await?;
                if aster_forge_utils::numbers::usize_to_i64(
                    primary_rows.len(),
                    "parent key length",
                )? != child_count
                {
                    return Err(AsterError::validation_error(
                        "implicit foreign key does not match parent primary key length",
                    ));
                }
                primary_rows
                    .get(aster_forge_utils::numbers::i64_to_usize(
                        sequence,
                        "foreign key position",
                    )?)
                    .ok_or_else(|| {
                        AsterError::validation_error("implicit foreign key position is invalid")
                    })?
                    .try_get_by_index::<String>(0)
                    .map_aster_err(migration_database_error)?
            };
            foreign_keys.push(ForeignKey {
                table: plan.name.clone(),
                name: format!("{}_fk_{}", plan.name, id),
                on_delete_columns: if matches!(
                    row.try_get::<String>("", "on_delete")
                        .map_aster_err(migration_database_error)?
                        .as_str(),
                    "SET NULL" | "SET DEFAULT"
                ) {
                    vec![column.clone()]
                } else {
                    vec![]
                },
                columns: vec![column],
                referenced_table,
                referenced_columns: vec![referenced_column],
                on_delete: ForeignKeyAction::parse(
                    &row.try_get::<String>("", "on_delete")
                        .map_aster_err(migration_database_error)?,
                )?,
                on_update: ForeignKeyAction::parse(
                    &row.try_get::<String>("", "on_update")
                        .map_aster_err(migration_database_error)?,
                )?,
            });
        }
    }
    Ok(foreign_keys)
}

pub(super) async fn count_foreign_key_violations<C>(
    db: &C,
    backend: DbBackend,
    foreign_key: &ForeignKey,
) -> Result<i64>
where
    C: ConnectionTrait,
{
    if backend == DbBackend::Sqlite {
        let id = foreign_key
            .name
            .rsplit_once("_fk_")
            .and_then(|(_, value)| value.parse::<i64>().ok())
            .ok_or_else(|| AsterError::internal_error("missing SQLite foreign key identity"))?;
        return scalar_i64(
            db,
            backend,
            &format!(
                "SELECT COUNT(*) FROM pragma_foreign_key_check({}) WHERE fkid={id}",
                quote_literal(&foreign_key.table)
            ),
        )
        .await;
    }
    let child_table = quote_ident(backend, &foreign_key.table);
    let parent_table = quote_ident(backend, &foreign_key.referenced_table);
    if foreign_key.columns.is_empty()
        || foreign_key.columns.len() != foreign_key.referenced_columns.len()
    {
        return Err(AsterError::validation_error(
            "foreign key metadata is incomplete",
        ));
    }
    let joined = foreign_key
        .columns
        .iter()
        .zip(&foreign_key.referenced_columns)
        .map(|(child, parent)| {
            format!(
                "child.{} = parent.{}",
                quote_ident(backend, child),
                quote_ident(backend, parent)
            )
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    let nonnull = foreign_key
        .columns
        .iter()
        .map(|column| format!("child.{} IS NOT NULL", quote_ident(backend, column)))
        .collect::<Vec<_>>()
        .join(" AND ");
    let sql = format!(
        "SELECT COUNT(*) FROM {child_table} child WHERE {nonnull} AND NOT EXISTS (SELECT 1 FROM {parent_table} parent WHERE {joined})"
    );
    scalar_i64(db, backend, &sql).await
}
