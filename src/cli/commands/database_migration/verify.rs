//! `database-migrate` 的复制后数据校验。
//!
//! 这里检查行数、唯一约束和外键完整性，给出是否可以切换到目标库的判断依据。

use std::collections::BTreeSet;

use sea_orm::{ConnectionTrait, DbBackend, Statement};

use crate::cli::common::database::migration_database_error;
use crate::cli::common::database::{quote_ident, quote_literal, scalar_i64};
use crate::errors::{AsterError, MapAsterErr, Result};

use super::model::{ConstraintCheck, CountMismatch, TablePlan, VerificationReport};
use super::plan::copy_table_order;

mod foreign_keys;

use foreign_keys::{count_foreign_key_violations, load_foreign_keys};

#[derive(Debug, Clone, Copy)]
struct ExpressionUniqueCheck {
    table: &'static str,
    constraint: &'static str,
    expressions: &'static [&'static str],
}

#[derive(Debug)]
struct UniqueIndex {
    table: String,
    name: String,
    columns: Vec<String>,
    is_primary: bool,
    collations: Vec<String>,
    mysql_collations: Vec<String>,
}

pub(super) async fn verify_target<C>(
    source: &C,
    target: &C,
    plans: &[TablePlan],
) -> Result<VerificationReport>
where
    C: ConnectionTrait,
{
    let mut verification = VerificationReport {
        checked: true,
        ..Default::default()
    };
    let target_backend = target.get_database_backend();

    for plan in plans {
        let target_columns =
            super::schema::load_column_type_rows(target, target_backend, &plan.name)
                .await?
                .into_iter()
                .map(|(name, _)| name)
                .collect::<BTreeSet<_>>();
        let missing_columns = plan
            .columns
            .iter()
            .filter(|column| !target_columns.contains(&column.name))
            .map(|column| format!("{}.{}", plan.name, column.name))
            .collect::<Vec<_>>();
        if !missing_columns.is_empty() {
            verification.missing_columns.extend(missing_columns);
        }
        let target_rows = super::helpers::count_rows(target, target_backend, &plan.name).await?;
        verification
            .target_row_counts
            .insert(plan.name.clone(), target_rows);
        if target_rows != plan.source_rows {
            verification.count_mismatches.push(CountMismatch {
                table: plan.name.clone(),
                source_rows: plan.source_rows,
                target_rows,
            });
        }
    }

    if !verification.missing_columns.is_empty() {
        return Ok(verification);
    }

    validate_single_active_index(source, source.get_database_backend()).await?;
    validate_single_active_index(target, target_backend).await?;
    let unique_indexes = load_unique_indexes(target, target_backend, plans).await?;
    let expected_indexes =
        load_unique_indexes(source, source.get_database_backend(), plans).await?;
    for expected in expected_indexes {
        if !unique_indexes.iter().any(|index| {
            index.table == expected.table
                && index.columns == expected.columns
                && index.is_primary == expected.is_primary
                && (source.get_database_backend() != DbBackend::MySql
                    || target_backend != DbBackend::MySql
                    || index.mysql_collations == expected.mysql_collations)
                && index_collations_match(
                    source.get_database_backend(),
                    target_backend,
                    &expected.collations,
                    &index.collations,
                )
        }) {
            verification.missing_unique_constraints.push(format!(
                "{}.({}){}",
                expected.table,
                expected.columns.join(","),
                if expected.is_primary {
                    " primary key"
                } else {
                    " unique"
                }
            ));
        }
    }
    let expression_checks = expression_unique_checks();
    verification.checked_unique_constraints = unique_indexes.len() + expression_checks.len();
    for index in unique_indexes {
        let violations = count_duplicate_groups(
            target,
            target_backend,
            &index.table,
            &index.columns,
            &index.collations,
        )
        .await?;
        if violations != 0 {
            verification.unique_conflicts.push(ConstraintCheck {
                table: index.table,
                constraint: if index.is_primary {
                    format!("{} (primary key)", index.name)
                } else {
                    index.name
                },
                columns: index.columns,
                violations,
            });
        }
    }

    for check in expression_checks {
        let violations =
            count_expression_duplicates(target, target_backend, check.table, check.expressions)
                .await?;
        if violations > 0 {
            verification.unique_conflicts.push(ConstraintCheck {
                table: check.table.to_string(),
                constraint: check.constraint.to_string(),
                columns: check
                    .expressions
                    .iter()
                    .map(|value| value.to_string())
                    .collect(),
                violations,
            });
        }
    }

    let foreign_keys = load_foreign_keys(target, target_backend, plans).await?;
    let expected_keys = load_foreign_keys(source, source.get_database_backend(), plans).await?;
    verification.expected_foreign_keys = expected_keys.len();
    verification.checked_foreign_keys = foreign_keys.len();
    let mut matched = vec![false; foreign_keys.len()];
    for expected in expected_keys {
        if let Some(index) = foreign_keys.iter().enumerate().position(|(index, key)| {
            !matched[index]
                && key.table == expected.table
                && key.columns == expected.columns
                && key.referenced_table == expected.referenced_table
                && key.referenced_columns == expected.referenced_columns
                && key.on_delete_columns == expected.on_delete_columns
                && key.on_delete == expected.on_delete
                && key.on_update == expected.on_update
        }) {
            matched[index] = true;
        } else {
            verification.missing_foreign_keys.push(format!(
                "{}.({}) -> {}.({})",
                expected.table,
                expected.columns.join(","),
                expected.referenced_table,
                expected.referenced_columns.join(",")
            ));
        }
    }
    for foreign_key in foreign_keys {
        let violations = count_foreign_key_violations(target, target_backend, &foreign_key).await?;
        if violations != 0 {
            verification.foreign_key_violations.push(ConstraintCheck {
                table: foreign_key.table,
                constraint: foreign_key.name,
                columns: foreign_key.columns,
                violations,
            });
        }
    }

    verification.constraint_checks_performed = true;
    Ok(verification)
}

/// Tables and readiness use the same observed row counts; do not query twice.
pub(super) fn populate_report_counts(
    verification: &VerificationReport,
    reports: &mut [super::model::TableReport],
) -> Result<()> {
    for report in reports {
        report.target_rows = *verification
            .target_row_counts
            .get(&report.name)
            .ok_or_else(|| AsterError::internal_error("missing verified table count"))?;
    }
    Ok(())
}

pub(super) fn verification_ready(verification: &VerificationReport) -> bool {
    verification.checked
        && verification.constraint_checks_performed
        && verification.missing_columns.is_empty()
        && verification.missing_unique_constraints.is_empty()
        && verification.missing_foreign_keys.is_empty()
        && verification.checked_foreign_keys == verification.expected_foreign_keys
        && verification.count_mismatches.is_empty()
        && verification.unique_conflicts.is_empty()
        && verification.foreign_key_violations.is_empty()
}

pub(super) fn verification_message(verification: &VerificationReport, ready: bool) -> String {
    if !verification.constraint_checks_performed {
        return format!(
            "missing_columns={} counts={} unique and foreign-key constraint checks not performed",
            verification.missing_columns.len(),
            verification.count_mismatches.len()
        );
    }
    if ready {
        return format!(
            "row counts matched; checked {} unique constraints and {} foreign keys",
            verification.checked_unique_constraints, verification.checked_foreign_keys
        );
    }

    format!(
        "missing_columns={} counts={} unique_conflicts={} foreign_key_violations={} foreign_keys_checked={}/{} missing_foreign_keys={} missing_unique_constraints={}",
        verification.missing_columns.len(),
        verification.count_mismatches.len(),
        verification.unique_conflicts.len(),
        verification.foreign_key_violations.len(),
        verification.checked_foreign_keys,
        verification.expected_foreign_keys,
        verification.missing_foreign_keys.len(),
        verification.missing_unique_constraints.len()
    )
}

async fn validate_single_active_index<C: ConnectionTrait>(
    db: &C,
    backend: DbBackend,
) -> Result<()> {
    let sql = match backend {
        DbBackend::Sqlite => {
            "SELECT sql FROM sqlite_master WHERE type='index' AND tbl_name='contact_verification_tokens' AND name='idx_contact_verification_tokens_single_active'"
        }
        DbBackend::Postgres => {
            "SELECT pg_get_indexdef(idx.indexrelid) FROM pg_index idx JOIN pg_class t ON t.oid=idx.indrelid JOIN pg_class i ON i.oid=idx.indexrelid JOIN pg_namespace ns ON ns.oid=t.relnamespace WHERE ns.nspname=current_schema() AND t.relname='contact_verification_tokens' AND i.relname='idx_contact_verification_tokens_single_active' AND idx.indisunique AND idx.indisvalid AND idx.indpred IS NULL"
        }
        DbBackend::MySql => {
            "SELECT CONCAT('unique ', GROUP_CONCAT(COALESCE(column_name, expression) ORDER BY seq_in_index SEPARATOR ',')) FROM information_schema.statistics WHERE table_schema=DATABASE() AND table_name='contact_verification_tokens' AND index_name='idx_contact_verification_tokens_single_active' AND non_unique=0 AND is_visible='YES' GROUP BY index_name"
        }
        _ => {
            return Err(AsterError::validation_error(
                "unsupported index verification backend",
            ));
        }
    };
    let row = db
        .query_one_raw(Statement::from_string(backend, sql))
        .await
        .map_aster_err(migration_database_error)?;
    let definition = row
        .map(|row| {
            row.try_get_by_index::<String>(0)
                .map_aster_err(migration_database_error)
        })
        .transpose()?;
    let mut tokens = normalized_index_definition(backend, &definition.unwrap_or_default())?;
    let null_cast = normalized_index_definition(backend, "NULL::integer")?;
    while let Some(index) = tokens.windows(3).position(|window| window == null_cast) {
        tokens.drain(index + 1..index + 3);
    }
    let keys = normalized_index_definition(
        backend,
        "user_id, channel, purpose, CASE WHEN consumed_at IS NULL THEN 1 ELSE NULL END",
    )?;
    let definition_matches = match backend {
        DbBackend::MySql => tokens
            .strip_prefix(normalized_index_definition(backend, "unique")?.as_slice())
            .is_some_and(|actual| actual == keys),
        DbBackend::Postgres => {
            tokens.starts_with(&normalized_index_definition(
                backend,
                "CREATE UNIQUE INDEX",
            )?) && tokens
                .windows(2)
                .position(|window| window == ["keyword:using", "word:btree"])
                .is_some_and(|index| tokens[index + 2..] == keys)
        }
        DbBackend::Sqlite => {
            tokens.starts_with(&normalized_index_definition(
                backend,
                "CREATE UNIQUE INDEX",
            )?) && tokens
                .windows(2)
                .position(|window| window == ["keyword:on", "word:contact_verification_tokens"])
                .is_some_and(|index| tokens[index + 2..] == keys)
        }
        _ => false,
    };
    if !definition_matches {
        return Err(AsterError::validation_error(
            "required unique index idx_contact_verification_tokens_single_active is missing or has an unexpected definition",
        ));
    }
    Ok(())
}

fn normalized_index_definition(backend: DbBackend, definition: &str) -> Result<Vec<String>> {
    let invalid =
        || AsterError::validation_error("required unique index has an unexpected definition");
    let mut characters = definition.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(character) = characters.next() {
        match character {
            value if value.is_ascii_whitespace() || matches!(value, '(' | ')' | ';') => {}
            ',' | '.' => tokens.push(character.to_string()),
            ':' if characters.next_if_eq(&':').is_some() => tokens.push("::".into()),
            '\"' | '`' | '[' => {
                let close = if character == '[' { ']' } else { character };
                let mut identifier = String::new();
                loop {
                    let value = characters.next().ok_or_else(invalid)?;
                    if value == close {
                        break;
                    }
                    if !value.is_ascii_alphanumeric() && value != '_' {
                        return Err(invalid());
                    }
                    identifier.push(if backend == DbBackend::Postgres {
                        value
                    } else {
                        value.to_ascii_lowercase()
                    });
                }
                tokens.push(format!("word:{identifier}"));
            }
            value if value.is_ascii_alphabetic() || value == '_' => {
                let mut word = value.to_ascii_lowercase().to_string();
                while let Some(next) =
                    characters.next_if(|value| value.is_ascii_alphanumeric() || *value == '_')
                {
                    word.push(next.to_ascii_lowercase());
                }
                let kind = if matches!(
                    word.as_str(),
                    "create"
                        | "unique"
                        | "index"
                        | "on"
                        | "using"
                        | "case"
                        | "when"
                        | "is"
                        | "null"
                        | "then"
                        | "else"
                        | "end"
                        | "integer"
                ) {
                    "keyword"
                } else {
                    "word"
                };
                tokens.push(format!("{kind}:{word}"));
            }
            value if value.is_ascii_digit() => {
                let mut number = value.to_string();
                while let Some(next) = characters.next_if(char::is_ascii_digit) {
                    number.push(next);
                }
                tokens.push(format!("number:{number}"));
            }
            // The supported expression has no string literals, comments or
            // operators. Reject these rather than erasing SQL token boundaries.
            _ => return Err(invalid()),
        }
    }
    Ok(tokens)
}

fn index_collations_match(
    source_backend: DbBackend,
    target_backend: DbBackend,
    source: &[String],
    target: &[String],
) -> bool {
    if source_backend == target_backend {
        source
            .iter()
            .map(|name| name.to_ascii_uppercase())
            .eq(target.iter().map(|name| name.to_ascii_uppercase()))
    } else {
        source
            .iter()
            .chain(target)
            .all(|name| name.eq_ignore_ascii_case("BINARY"))
    }
}

async fn load_unique_indexes<C>(
    db: &C,
    backend: DbBackend,
    plans: &[TablePlan],
) -> Result<Vec<UniqueIndex>>
where
    C: ConnectionTrait,
{
    let table_filter = copy_table_order()?
        .iter()
        .map(|table| quote_literal(table))
        .collect::<Vec<_>>()
        .join(", ");
    match backend {
        DbBackend::Postgres => {
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM pg_index idx JOIN pg_class t ON t.oid=idx.indrelid JOIN pg_namespace ns ON ns.oid=t.relnamespace WHERE ns.nspname=current_schema() AND t.relname IN ({table_filter}) AND idx.indisunique AND COALESCE((to_jsonb(idx)->>'indnullsnotdistinct')::boolean, false)")).await? > 0 {
                return Err(AsterError::validation_error("NULLS NOT DISTINCT unique indexes are unsupported by migration verification"));
            }
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM pg_index idx JOIN pg_class t ON t.oid=idx.indrelid JOIN pg_namespace ns ON ns.oid=t.relnamespace WHERE ns.nspname=current_schema() AND t.relname IN ({table_filter}) AND idx.indisunique AND idx.indpred IS NOT NULL")).await? > 0 {
                return Err(AsterError::validation_error("partial unique indexes are unsupported by migration verification"));
            }
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM pg_index idx JOIN pg_class t ON t.oid=idx.indrelid JOIN pg_namespace ns ON ns.oid=t.relnamespace JOIN pg_class i ON i.oid=idx.indexrelid WHERE ns.nspname=current_schema() AND t.relname IN ({table_filter}) AND idx.indisunique AND idx.indexprs IS NOT NULL AND NOT (t.relname='contact_verification_tokens' AND i.relname='idx_contact_verification_tokens_single_active')")).await? > 0 {
                return Err(AsterError::validation_error("custom expression unique indexes are unsupported by migration verification"));
            }
            let sql = format!(
                "SELECT t.relname AS table_name, i.relname AS index_name, \
                        string_agg(a.attname, ',' ORDER BY cols.ordinality) AS columns, \
                        idx.indisprimary AS is_primary \
                 FROM pg_index idx \
                 JOIN pg_class t ON t.oid = idx.indrelid \
                 JOIN pg_namespace ns ON ns.oid = t.relnamespace \
                 JOIN pg_class i ON i.oid = idx.indexrelid \
                 JOIN LATERAL unnest(idx.indkey) WITH ORDINALITY AS cols(attnum, ordinality) ON TRUE \
                 JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = cols.attnum \
                 WHERE ns.nspname = current_schema() \
                   AND t.relname IN ({table_filter}) \
                   AND idx.indisunique AND idx.indisvalid AND cols.ordinality <= idx.indnkeyatts \
                   AND idx.indexprs IS NULL \
                 GROUP BY t.relname, i.relname, idx.indisprimary \
                 ORDER BY t.relname, i.relname"
            );
            let rows = db
                .query_all_raw(Statement::from_string(backend, sql))
                .await
                .map_aster_err(migration_database_error)?;
            rows.into_iter()
                .map(|row| {
                    Ok(UniqueIndex {
                        table: row
                            .try_get_by_index::<String>(0)
                            .map_aster_err(migration_database_error)?,
                        name: row
                            .try_get_by_index::<String>(1)
                            .map_aster_err(migration_database_error)?,
                        columns: row
                            .try_get_by_index::<String>(2)
                            .map_aster_err(migration_database_error)?
                            .split(',')
                            .map(str::to_string)
                            .collect(),
                        is_primary: row
                            .try_get_by_index::<bool>(3)
                            .map_aster_err(migration_database_error)?,
                        collations: vec![],
                        mysql_collations: vec![],
                    })
                })
                .collect()
        }
        DbBackend::MySql => {
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM information_schema.statistics WHERE table_schema=DATABASE() AND table_name IN ({table_filter}) AND non_unique=0 AND sub_part IS NOT NULL")).await? > 0 {
                return Err(AsterError::validation_error("prefix unique indexes are unsupported by migration verification"));
            }
            if scalar_i64(db, backend, &format!("SELECT COUNT(*) FROM information_schema.statistics WHERE table_schema=DATABASE() AND table_name IN ({table_filter}) AND non_unique=0 AND column_name IS NULL AND NOT (table_name='contact_verification_tokens' AND index_name='idx_contact_verification_tokens_single_active')")).await? > 0 {
                return Err(AsterError::validation_error("custom expression unique indexes are unsupported by migration verification"));
            }
            let sql = format!(
                "SELECT s.table_name, s.index_name, \
                        GROUP_CONCAT(s.column_name ORDER BY s.seq_in_index SEPARATOR ',') AS columns, \
                        CASE WHEN s.index_name = 'PRIMARY' THEN 1 ELSE 0 END AS is_primary, \
                        GROUP_CONCAT(COALESCE(c.collation_name, '') ORDER BY s.seq_in_index SEPARATOR ',') \
                 FROM information_schema.statistics s \
                 JOIN information_schema.columns c ON c.table_schema=s.table_schema AND c.table_name=s.table_name AND c.column_name=s.column_name \
                 WHERE s.table_schema = DATABASE() \
                   AND s.table_name IN ({table_filter}) \
                   AND s.non_unique = 0 \
                   AND NOT (s.table_name='contact_verification_tokens' AND s.index_name='idx_contact_verification_tokens_single_active') \
                 GROUP BY s.table_name, s.index_name \
                 ORDER BY s.table_name, s.index_name"
            );
            let rows = db
                .query_all_raw(Statement::from_string(backend, sql))
                .await
                .map_aster_err(migration_database_error)?;
            rows.into_iter()
                .map(|row| {
                    Ok(UniqueIndex {
                        table: row
                            .try_get_by_index::<String>(0)
                            .map_aster_err(migration_database_error)?,
                        name: row
                            .try_get_by_index::<String>(1)
                            .map_aster_err(migration_database_error)?,
                        columns: row
                            .try_get_by_index::<String>(2)
                            .map_aster_err(migration_database_error)?
                            .split(',')
                            .map(str::to_string)
                            .collect(),
                        is_primary: row
                            .try_get_by_index::<bool>(3)
                            .map_aster_err(migration_database_error)?,
                        collations: vec![],
                        mysql_collations: row
                            .try_get_by_index::<String>(4)
                            .map_aster_err(migration_database_error)?
                            .split(',')
                            .map(str::to_string)
                            .collect(),
                    })
                })
                .collect()
        }
        DbBackend::Sqlite => load_sqlite_unique_indexes(db, plans).await,
        _ => Err(AsterError::validation_error(
            "unsupported database backend for unique index verification",
        )),
    }
}

async fn load_sqlite_unique_indexes<C>(db: &C, plans: &[TablePlan]) -> Result<Vec<UniqueIndex>>
where
    C: ConnectionTrait,
{
    let mut indexes = Vec::new();
    let mut seen = BTreeSet::new();
    for plan in plans {
        let primary_rows = db
            .query_all_raw(Statement::from_string(
                DbBackend::Sqlite,
                format!(
                    "SELECT name FROM pragma_table_info({}) WHERE pk > 0 ORDER BY pk",
                    quote_literal(&plan.name)
                ),
            ))
            .await
            .map_aster_err(migration_database_error)?;
        let primary_key = primary_rows
            .into_iter()
            .map(|row| {
                row.try_get_by_index::<String>(0)
                    .map_aster_err(migration_database_error)
            })
            .collect::<Result<Vec<_>>>()?;
        let sql = format!("PRAGMA index_list({})", quote_literal(&plan.name));
        let rows = db
            .query_all_raw(Statement::from_string(DbBackend::Sqlite, sql))
            .await
            .map_aster_err(migration_database_error)?;

        for row in rows {
            let unique: i32 = row
                .try_get("", "unique")
                .map_aster_err(migration_database_error)?;
            if unique == 0 {
                continue;
            }

            let partial: i32 = row
                .try_get("", "partial")
                .map_aster_err(migration_database_error)?;
            if partial != 0 {
                return Err(AsterError::validation_error(
                    "partial unique indexes are unsupported by migration verification",
                ));
            }
            let name: String = row
                .try_get("", "name")
                .map_aster_err(migration_database_error)?;
            if plan.name == "contact_verification_tokens"
                && name == "idx_contact_verification_tokens_single_active"
            {
                continue;
            }
            let origin: String = row
                .try_get("", "origin")
                .map_aster_err(migration_database_error)?;
            let info_sql = format!(
                "SELECT * FROM pragma_index_xinfo({}) WHERE key=1 ORDER BY seqno",
                quote_literal(&name)
            );
            let info_rows = db
                .query_all_raw(Statement::from_string(DbBackend::Sqlite, info_sql))
                .await
                .map_aster_err(migration_database_error)?;
            let mut columns = Vec::new();
            let mut collations = Vec::new();
            for info_row in info_rows {
                let column_name = info_row
                    .try_get::<Option<String>>("", "name")
                    .map_aster_err(migration_database_error)?;
                let column_name = column_name.ok_or_else(|| AsterError::validation_error("custom expression unique indexes are unsupported by migration verification"))?;
                columns.push(column_name);
                collations.push(
                    info_row
                        .try_get::<String>("", "coll")
                        .map_aster_err(migration_database_error)?,
                );
            }
            if columns.is_empty() || seen.contains(&(plan.name.clone(), name.clone())) {
                continue;
            }

            indexes.push(UniqueIndex {
                table: plan.name.clone(),
                name: name.clone(),
                columns,
                is_primary: origin == "pk",
                collations,
                mysql_collations: vec![],
            });
            seen.insert((plan.name.clone(), name));
        }
        // Rowid aliases have no physical primary-key index. Other primary keys
        // must use index_xinfo's key collations, not the column defaults.
        if !primary_key.is_empty()
            && !indexes
                .iter()
                .any(|index| index.table == plan.name && index.is_primary)
        {
            indexes.push(UniqueIndex {
                table: plan.name.clone(),
                name: format!("{}_primary_key", plan.name),
                columns: primary_key,
                is_primary: true,
                collations: vec![],
                mysql_collations: vec![],
            });
        }
    }
    Ok(indexes)
}

async fn count_duplicate_groups<C>(
    db: &C,
    backend: DbBackend,
    table: &str,
    columns: &[String],
    collations: &[String],
) -> Result<i64>
where
    C: ConnectionTrait,
{
    let table_ident = quote_ident(backend, table);
    let select_cols = columns
        .iter()
        .enumerate()
        .map(|(index, column)| match collations.get(index) {
            Some(collation) => format!(
                "{} COLLATE {}",
                quote_ident(backend, column),
                quote_ident(backend, collation)
            ),
            None => quote_ident(backend, column),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let null_filter = columns
        .iter()
        .map(|column| format!("{} IS NOT NULL", quote_ident(backend, column)))
        .collect::<Vec<_>>()
        .join(" AND ");
    let where_clause = if null_filter.is_empty() {
        String::new()
    } else {
        format!(" WHERE {null_filter}")
    };
    let inner = format!(
        "SELECT 1 FROM {table_ident}{where_clause} GROUP BY {select_cols} HAVING COUNT(*) > 1"
    );
    let sql = format!("SELECT COUNT(*) FROM ({inner}) AS duplicate_groups");
    scalar_i64(db, backend, &sql).await
}

fn expression_unique_checks() -> &'static [ExpressionUniqueCheck] {
    &[ExpressionUniqueCheck {
        table: "contact_verification_tokens",
        constraint: "idx_contact_verification_tokens_single_active",
        expressions: &[
            "user_id",
            "channel",
            "purpose",
            "CASE WHEN consumed_at IS NULL THEN 1 ELSE NULL END",
        ],
    }]
}

async fn count_expression_duplicates<C>(
    db: &C,
    backend: DbBackend,
    table: &str,
    expressions: &[&str],
) -> Result<i64>
where
    C: ConnectionTrait,
{
    let table = quote_ident(backend, table);
    let where_clause = expressions
        .iter()
        .map(|expression| format!("({expression}) IS NOT NULL"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let group_by = expressions.join(", ");
    scalar_i64(
        db,
        backend,
        &format!(
            "SELECT COUNT(*) FROM (SELECT 1 FROM {table} WHERE {where_clause} GROUP BY {group_by} HAVING COUNT(*) > 1) AS duplicate_groups"
        ),
    )
    .await
}

#[cfg(test)]
mod tests;
