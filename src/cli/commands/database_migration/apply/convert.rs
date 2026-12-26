//! `database-migrate` 的行值解码与类型转换。
//!
//! 这里负责把源库查询结果解码成统一的中间表示，再按目标列类型转换成
//! 可插入目标库的参数值。

use std::collections::BTreeMap;

use chrono::{DateTime, FixedOffset};
use sea_orm::{QueryResult, TryGetError, Value};

use crate::errors::{AsterError, Result};

use crate::cli::commands::database_migration::helpers::parse_bool;
use crate::cli::commands::database_migration::model::{BindingKind, CellValue, TablePlan};

/// Decodes a source row and converts each cell into the target backend value shape.
pub(super) fn decode_row_values(
    row: &QueryResult,
    plan: &TablePlan,
    target_type_hints: &BTreeMap<String, BindingKind>,
) -> Result<Vec<Value>> {
    plan.columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            let target_kind = target_type_hints
                .get(&column.name)
                .copied()
                .ok_or_else(|| {
                    AsterError::validation_error(format!(
                        "missing target type hint for {}.{}",
                        plan.name, column.name
                    ))
                })?;
            let cell = decode_source_cell(
                row,
                index,
                column.binding_kind,
                &column.raw_type,
                &plan.name,
                &column.name,
            )?;
            cell_into_target_value(cell, target_kind, &plan.name, &column.name)
        })
        .collect()
}

fn decode_source_cell(
    row: &QueryResult,
    index: usize,
    source_kind: BindingKind,
    raw_type: &str,
    table_name: &str,
    column_name: &str,
) -> Result<CellValue> {
    let decode_error = |_: TryGetError| {
        AsterError::database_operation(format!(
            "failed to decode {}.{} as '{}' (value redacted)",
            table_name, column_name, raw_type
        ))
    };

    match source_kind {
        BindingKind::Bool => {
            // SQLite and MySQL bool decoding accepts every nonzero integer.
            // Inspect the integer first, before that conversion can erase it.
            let integer = row
                .try_get_by_index_nullable::<Option<i64>>(index)
                .or_else(|_| {
                    row.try_get_by_index_nullable::<Option<i32>>(index)
                        .map(|value| value.map(i64::from))
                })
                .or_else(|_| {
                    row.try_get_by_index_nullable::<Option<i8>>(index)
                        .map(|value| value.map(i64::from))
                })
                .or_else(|_| {
                    row.try_get_by_index_nullable::<Option<u32>>(index)
                        .map(|value| value.map(i64::from))
                })
                .or_else(|_| {
                    row.try_get_by_index_nullable::<Option<u8>>(index)
                        .map(|value| value.map(i64::from))
                });
            if let Ok(value) = integer {
                return value.map_or(Ok(CellValue::Null), |value| match value {
                    0 => Ok(CellValue::Bool(false)),
                    1 => Ok(CellValue::Bool(true)),
                    _ => Err(AsterError::database_operation(format!(
                        "failed to decode {table_name}.{column_name}: boolean must be 0, 1, or NULL (value redacted)"
                    ))),
                });
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<u64>>(index) {
                return value.map_or(Ok(CellValue::Null), |value| match value {
                    0 => Ok(CellValue::Bool(false)),
                    1 => Ok(CellValue::Bool(true)),
                    _ => Err(AsterError::database_operation(format!(
                        "failed to decode {table_name}.{column_name}: boolean must be 0, 1, or NULL (value redacted)"
                    ))),
                });
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<bool>>(index) {
                return Ok(value.map_or(CellValue::Null, CellValue::Bool));
            }
            Err(AsterError::database_operation(format!(
                "failed to decode {table_name}.{column_name} as boolean (value redacted)"
            )))
        }
        BindingKind::Int32 | BindingKind::Int64 => {
            if let Ok(value) = row.try_get_by_index_nullable::<Option<i64>>(index) {
                return Ok(value.map_or(CellValue::Null, CellValue::Int64));
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<i32>>(index) {
                return Ok(
                    value.map_or(CellValue::Null, |value| CellValue::Int64(i64::from(value)))
                );
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<i16>>(index) {
                return Ok(
                    value.map_or(CellValue::Null, |value| CellValue::Int64(i64::from(value)))
                );
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<u64>>(index) {
                return match value {
                    Some(value) => Ok(CellValue::Int64(i64::try_from(value).map_err(|_| {
                        AsterError::database_operation(format!(
                            "failed to decode {}.{} as '{}': unsigned integer does not fit into i64",
                            table_name, column_name, raw_type
                        ))
                    })?)),
                    None => Ok(CellValue::Null),
                };
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<u32>>(index) {
                return Ok(
                    value.map_or(CellValue::Null, |value| CellValue::Int64(i64::from(value)))
                );
            }
            let value = row
                .try_get_by_index_nullable::<Option<bool>>(index)
                .map_err(decode_error)?;
            Ok(value.map_or(CellValue::Null, |value| {
                CellValue::Int64(if value { 1 } else { 0 })
            }))
        }
        BindingKind::Float32 | BindingKind::Float64 => {
            if let Ok(value) = row.try_get_by_index_nullable::<Option<f64>>(index) {
                return Ok(value.map_or(CellValue::Null, CellValue::Float64));
            }
            if let Ok(value) = row.try_get_by_index_nullable::<Option<f32>>(index) {
                return Ok(value.map_or(CellValue::Null, |value| CellValue::Float64(value as f64)));
            }
            let value = row
                .try_get_by_index_nullable::<Option<i64>>(index)
                .map_err(decode_error)?;
            value.map_or(Ok(CellValue::Null), |value| {
                exact_integer_float(value)
                    .map(CellValue::Float64)
                    .ok_or_else(|| AsterError::database_operation(format!(
                        "failed to decode {table_name}.{column_name}: refusing a potentially lossy conversion"
                    )))
            })
        }
        BindingKind::Bytes => {
            let value = row
                .try_get_by_index_nullable::<Option<Vec<u8>>>(index)
                .map_err(decode_error)?;
            Ok(value.map_or(CellValue::Null, CellValue::Bytes))
        }
        BindingKind::TimestampWithTimeZone | BindingKind::TimestampPrecision(_) => {
            let value = row
                .try_get_by_index_nullable::<Option<DateTime<FixedOffset>>>(index)
                .map_err(decode_error)?;
            Ok(value.map_or(CellValue::Null, CellValue::Timestamp))
        }
        BindingKind::Json | BindingKind::Jsonb => {
            let value = row
                .try_get_by_index_nullable::<Option<String>>(index)
                .map_err(decode_error)?;
            if let Some(value) = value {
                serde_json::from_str::<Box<serde_json::value::RawValue>>(&value).map_err(|_| {
                    AsterError::database_operation("invalid source JSON (value redacted)")
                })?;
                Ok(CellValue::Json(value))
            } else {
                Ok(CellValue::Null)
            }
        }
        BindingKind::String => {
            let value = row
                .try_get_by_index_nullable::<Option<String>>(index)
                .map_err(decode_error)?;
            Ok(value.map_or(CellValue::Null, CellValue::String))
        }
    }
}

fn cell_into_target_value(
    cell: CellValue,
    target_kind: BindingKind,
    table_name: &str,
    column_name: &str,
) -> Result<Value> {
    let conversion_error = |detail: &str| {
        AsterError::database_operation(format!(
            "failed to convert {}.{} for target binding: {detail}",
            table_name, column_name
        ))
    };

    if matches!(target_kind, BindingKind::Float32) {
        let value = match &cell {
            CellValue::Null => None,
            CellValue::Bool(value) => Some(if *value { 1.0 } else { 0.0 }),
            CellValue::Int64(value) => Some(exact_integer_float(*value).ok_or_else(|| {
                conversion_error("integer cannot be represented exactly as float")
            })?),
            CellValue::Float64(value) => Some(*value),
            CellValue::String(value) => Some(
                value
                    .parse::<f64>()
                    .map_err(|_| conversion_error("invalid float"))?,
            ),
            CellValue::Json(_) | CellValue::Bytes(_) | CellValue::Timestamp(_) => {
                return Err(conversion_error("unsupported source type for float target"));
            }
        };
        if value.is_some_and(|value| !value.is_finite() || f64::from(narrow_float(value)) != value)
        {
            return Err(conversion_error(
                "target float precision would lose numeric value",
            ));
        }
        return Ok(value.map(narrow_float).into());
    }

    if let BindingKind::TimestampPrecision(precision) = target_kind {
        let value = match &cell {
            CellValue::Timestamp(value) => Some(*value),
            CellValue::String(value) => Some(
                DateTime::parse_from_rfc3339(value)
                    .map_err(|_| conversion_error("invalid timestamp"))?,
            ),
            CellValue::Null => None,
            CellValue::Bool(_)
            | CellValue::Int64(_)
            | CellValue::Float64(_)
            | CellValue::Json(_)
            | CellValue::Bytes(_) => {
                return Err(conversion_error("unsupported timestamp value"));
            }
        };
        let reject =
            || conversion_error("target timestamp precision would lose fractional seconds");
        // `9 - precision` only for precision <= 9; a higher precision is
        // rejected the same way before the exponent is evaluated.
        let Some(sub_nanos_divisor) = 9_u32.checked_sub(precision).map(|exp| 10_u32.pow(exp))
        else {
            return Err(reject());
        };
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "sub_nanos_divisor is 10^k with k >= 0, so the modulo cannot divide by zero."
        )]
        if value.is_some_and(|value| value.timestamp_subsec_nanos() % sub_nanos_divisor != 0) {
            return Err(reject());
        }
    }
    Ok(match target_kind {
        BindingKind::Bool => match cell {
            CellValue::Null => Option::<bool>::None.into(),
            CellValue::Bool(value) => Some(value).into(),
            CellValue::Int64(0) => Some(false).into(),
            CellValue::Int64(1) => Some(true).into(),
            CellValue::Int64(_) => {
                return Err(conversion_error("boolean must be 0, 1, or NULL"));
            }
            CellValue::String(value) => Some(
                parse_bool(&value)
                    .ok_or_else(|| conversion_error("string value is not a valid boolean"))?,
            )
            .into(),
            CellValue::Float64(_)
            | CellValue::Json(_)
            | CellValue::Bytes(_)
            | CellValue::Timestamp(_) => {
                return Err(conversion_error(
                    "unsupported source type for boolean target",
                ));
            }
        },
        BindingKind::Int32 => match cell {
            CellValue::Null => Option::<i32>::None.into(),
            CellValue::Bool(value) => Some(if value { 1 } else { 0 }).into(),
            CellValue::Int64(value) => Some(
                i32::try_from(value)
                    .map_err(|_| conversion_error("integer overflow while converting to i32"))?,
            )
            .into(),
            CellValue::String(value) => Some(
                value
                    .parse::<i32>()
                    .map_err(|_| conversion_error("string value is not a valid i32"))?,
            )
            .into(),
            CellValue::Float64(_)
            | CellValue::Json(_)
            | CellValue::Bytes(_)
            | CellValue::Timestamp(_) => {
                return Err(conversion_error("unsupported source type for int32 target"));
            }
        },
        BindingKind::Int64 => match cell {
            CellValue::Null => Option::<i64>::None.into(),
            CellValue::Bool(value) => Some(if value { 1_i64 } else { 0_i64 }).into(),
            CellValue::Int64(value) => Some(value).into(),
            CellValue::String(value) => Some(
                value
                    .parse::<i64>()
                    .map_err(|_| conversion_error("string value is not a valid i64"))?,
            )
            .into(),
            CellValue::Float64(_)
            | CellValue::Json(_)
            | CellValue::Bytes(_)
            | CellValue::Timestamp(_) => {
                return Err(conversion_error("unsupported source type for int64 target"));
            }
        },
        BindingKind::Float32 | BindingKind::Float64 => match cell {
            CellValue::Null => Option::<f64>::None.into(),
            CellValue::Bool(value) => Some(if value { 1_f64 } else { 0_f64 }).into(),
            CellValue::Int64(value) => Some(exact_integer_float(value).ok_or_else(|| {
                conversion_error("refusing a potentially lossy conversion from integer to float")
            })?)
            .into(),
            CellValue::Float64(value) => {
                if value.is_nan() {
                    return Err(conversion_error(
                        "NaN cannot be preserved by all target backends",
                    ));
                }
                Some(value).into()
            }
            CellValue::String(value) => {
                let value = value
                    .parse::<f64>()
                    .map_err(|_| conversion_error("string value is not a valid f64"))?;
                if value.is_nan() {
                    return Err(conversion_error(
                        "NaN cannot be preserved by all target backends",
                    ));
                }
                Some(value).into()
            }
            CellValue::Json(_) | CellValue::Bytes(_) | CellValue::Timestamp(_) => {
                return Err(conversion_error("unsupported source type for float target"));
            }
        },
        BindingKind::String => match cell {
            CellValue::Null => Option::<String>::None.into(),
            CellValue::Bool(value) => Some(value.to_string()).into(),
            CellValue::Int64(value) => Some(value.to_string()).into(),
            CellValue::Float64(value) => Some(value.to_string()).into(),
            CellValue::Json(value) => Some(value).into(),
            CellValue::String(value) => Some(value).into(),
            CellValue::Timestamp(value) => Some(value.to_rfc3339()).into(),
            CellValue::Bytes(_) => {
                return Err(conversion_error(
                    "cannot losslessly convert bytes into string",
                ));
            }
        },
        BindingKind::Json | BindingKind::Jsonb => match cell {
            CellValue::Null => Option::<String>::None.into(),
            CellValue::Json(value) | CellValue::String(value) => {
                serde_json::from_str::<Box<serde_json::value::RawValue>>(&value)
                    .map_err(|_| conversion_error("string value is not valid JSON"))?;
                Some(value).into()
            }
            CellValue::Bool(_)
            | CellValue::Int64(_)
            | CellValue::Float64(_)
            | CellValue::Bytes(_)
            | CellValue::Timestamp(_) => {
                return Err(conversion_error("unsupported source type for JSON target"));
            }
        },
        BindingKind::Bytes => match cell {
            CellValue::Null => Option::<Vec<u8>>::None.into(),
            CellValue::Bytes(value) => Some(value).into(),
            CellValue::Bool(_)
            | CellValue::Int64(_)
            | CellValue::Float64(_)
            | CellValue::Json(_)
            | CellValue::String(_)
            | CellValue::Timestamp(_) => {
                return Err(conversion_error("unsupported source type for bytes target"));
            }
        },
        BindingKind::TimestampWithTimeZone | BindingKind::TimestampPrecision(_) => match cell {
            CellValue::Null => Option::<DateTime<FixedOffset>>::None.into(),
            CellValue::Timestamp(value) => Some(value).into(),
            CellValue::String(value) => {
                Some(DateTime::parse_from_rfc3339(&value).map_err(|_| {
                    conversion_error("string value is not a valid RFC3339 timestamp")
                })?)
                .into()
            }
            CellValue::Bool(_)
            | CellValue::Int64(_)
            | CellValue::Float64(_)
            | CellValue::Json(_)
            | CellValue::Bytes(_) => {
                return Err(conversion_error(
                    "unsupported source type for timestamp target",
                ));
            }
        },
    })
}

fn exact_integer_float(value: i64) -> Option<f64> {
    let magnitude = value.unsigned_abs();
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "leading_zeros() <= u64::BITS for u64, so the subtraction cannot underflow."
    )]
    let bits = u64::BITS - magnitude.leading_zeros();
    // Every bit beyond the mantissa must be zero. No float-to-int cast: those
    // saturate and can incorrectly accept i64::MAX at the signed boundary.
    (bits <= f64::MANTISSA_DIGITS
        || magnitude.trailing_zeros() >= bits.saturating_sub(f64::MANTISSA_DIGITS))
    .then_some(value as f64)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "callers validate exact f32 round trips before binding"
)]
fn narrow_float(value: f64) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use sea_orm::Value;

    use super::{BindingKind, CellValue, cell_into_target_value};

    #[test]
    fn float64_target_rejects_nan_without_rejecting_infinity() {
        for cell in [
            CellValue::Float64(f64::NAN),
            CellValue::String("NaN".into()),
        ] {
            let error =
                cell_into_target_value(cell, BindingKind::Float64, "fixture", "value").unwrap_err();
            assert!(error.message().contains("fixture.value"));
            assert!(error.message().contains("NaN cannot be preserved"));
        }
        for value in [f64::NEG_INFINITY, -0.0, 0.5, f64::INFINITY] {
            assert_eq!(
                cell_into_target_value(
                    CellValue::Float64(value),
                    BindingKind::Float64,
                    "fixture",
                    "value",
                )
                .unwrap(),
                Value::Double(Some(value))
            );
        }
    }

    #[test]
    fn float32_target_rejects_rounding() {
        for (number, valid) in [
            (16_777_216.0, true),
            (16_777_217.0, false),
            (0.5, true),
            (0.1, false),
        ] {
            let result = cell_into_target_value(
                CellValue::Float64(number),
                BindingKind::Float32,
                "fixture",
                "value",
            );
            assert_eq!(result.is_ok(), valid);
            if let Ok(value) = result {
                assert!(matches!(value, Value::Float(Some(_))));
            }
        }
        assert_eq!(
            cell_into_target_value(CellValue::Null, BindingKind::Float32, "fixture", "value")
                .unwrap(),
            Value::Float(None)
        );
    }

    #[test]
    fn null_uses_the_target_parameter_type_for_every_binding() {
        for (kind, expected) in [
            (BindingKind::Bool, Value::Bool(None)),
            (BindingKind::Int32, Value::Int(None)),
            (BindingKind::Int64, Value::BigInt(None)),
            (BindingKind::Float64, Value::Double(None)),
            (BindingKind::String, Value::String(None)),
            (BindingKind::Json, Value::String(None)),
            (BindingKind::Bytes, Value::Bytes(None)),
            (
                BindingKind::TimestampWithTimeZone,
                Value::ChronoDateTimeWithTimeZone(None),
            ),
        ] {
            assert_eq!(
                cell_into_target_value(CellValue::Null, kind, "fixture", "nullable").unwrap(),
                expected
            );
        }
    }

    #[test]
    fn conversion_preserves_integer_bounds_and_rejects_invalid_values_without_echoing_them() {
        for integer in [i64::MIN, i64::MAX] {
            assert_eq!(
                cell_into_target_value(
                    CellValue::Int64(integer),
                    BindingKind::Int64,
                    "fixture",
                    "integer"
                )
                .unwrap(),
                Value::BigInt(Some(integer))
            );
            assert!(
                cell_into_target_value(
                    CellValue::Int64(integer),
                    BindingKind::Int32,
                    "fixture",
                    "integer"
                )
                .is_err()
            );
        }
        for kind in [
            BindingKind::Bool,
            BindingKind::Int32,
            BindingKind::Int64,
            BindingKind::Float64,
            BindingKind::Json,
            BindingKind::TimestampWithTimeZone,
        ] {
            let error = cell_into_target_value(
                CellValue::String("private-invalid-value".into()),
                kind,
                "fixture",
                "value",
            )
            .unwrap_err();
            assert!(!error.message().contains("private-invalid-value"));
        }
        let bytes = vec![0, 255, 128, 10];
        assert_eq!(
            cell_into_target_value(
                CellValue::Bytes(bytes.clone()),
                BindingKind::Bytes,
                "fixture",
                "bytes"
            )
            .unwrap(),
            Value::Bytes(Some(bytes))
        );
    }

    #[test]
    fn string_bool_cells_convert_into_bool_values() {
        let value = cell_into_target_value(
            CellValue::String("true".to_string()),
            BindingKind::Bool,
            "users",
            "enabled",
        )
        .expect("boolean conversion should succeed");

        assert_eq!(value, Value::from(Some(true)));
    }

    #[test]
    fn string_timestamp_cells_convert_into_timestamp_values() {
        let raw = "2026-04-15T12:34:56+08:00";
        let value = cell_into_target_value(
            CellValue::String(raw.to_string()),
            BindingKind::TimestampWithTimeZone,
            "audit_logs",
            "created_at",
        )
        .expect("timestamp conversion should succeed");
        let parsed = DateTime::parse_from_rfc3339(raw).expect("fixture timestamp should parse");

        assert_eq!(value, Value::from(Some(parsed)));
    }

    #[test]
    fn raw_json_preserves_large_numbers_and_private_marker_objects() {
        for raw in [
            r#"{"n":18446744073709551617}"#,
            r#"{"$serde_json::private::Number":"1.0"}"#,
        ] {
            assert_eq!(
                cell_into_target_value(
                    CellValue::Json(raw.into()),
                    BindingKind::Json,
                    "fixture",
                    "json"
                )
                .unwrap(),
                Value::String(Some(raw.into()))
            );
        }
    }

    #[test]
    fn timestamp_precision_rejects_silent_rounding_and_accepts_exact_values() {
        for (raw, precision, success) in [
            ("2026-11-28T01:02:03.123456Z", 0, false),
            ("2026-11-28T01:02:03Z", 0, true),
            ("2026-11-28T01:02:03.123456Z", 6, true),
        ] {
            assert_eq!(
                cell_into_target_value(
                    CellValue::String(raw.into()),
                    BindingKind::TimestampPrecision(precision),
                    "fixture",
                    "created_at"
                )
                .is_ok(),
                success
            );
        }
    }

    #[test]
    fn bytes_cannot_convert_into_string_values() {
        let error = cell_into_target_value(
            CellValue::Bytes(vec![1, 2, 3]),
            BindingKind::String,
            "minecraft_textures",
            "storage_key",
        )
        .expect_err("bytes to string conversion should fail");

        assert!(
            error
                .message()
                .contains("cannot losslessly convert bytes into string"),
            "unexpected error: {}",
            error.message()
        );
    }

    #[test]
    fn integer_float_conversion_is_exact_at_mantissa_and_signed_bounds() {
        for value in [0, 1, -1, 1_i64 << 53, (1_i64 << 53) + 2, i64::MIN] {
            assert!(
                cell_into_target_value(
                    CellValue::Int64(value),
                    BindingKind::Float64,
                    "users",
                    "id"
                )
                .is_ok()
            );
        }
        for value in [(1_i64 << 53) + 1, -((1_i64 << 53) + 1), i64::MAX] {
            let error = cell_into_target_value(
                CellValue::Int64(value),
                BindingKind::Float64,
                "users",
                "id",
            )
            .unwrap_err();
            assert!(error.message().contains("users.id"));
            assert!(
                error
                    .message()
                    .contains("refusing a potentially lossy conversion")
            );
            assert!(!error.message().contains(&value.to_string()));
        }
    }
}
