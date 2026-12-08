//! Config shapes from earlier releases that startup refuses, naming each old key and the
//! replacement to write.
//!
//! A plain `unknown field` error only names the key; these refusals hand the operator the exact
//! snippet instead, built from the values the old keys hold.

use crate::errors::{AsterError, Result};
use config::{Config as RawConfig, Value};
use std::fmt::Write as _;
use std::path::Path;

/// The `[logging]` keys that `[[logging.outputs]]` replaced, in the order they are reported.
const EARLIER_LOGGING_KEYS: [&str; 4] = ["format", "file", "enable_rotation", "max_backups"];

/// Refuses every earlier config shape found in the merged file and environment sources.
///
/// # Errors
/// Returns a config error naming the old keys, their replacement and the snippet to write.
pub(super) fn refuse_earlier_shapes(raw: &RawConfig, config_path: &Path) -> Result<()> {
    // TODO(AF #415): replace with a declared config migration
    // TODO(1.0): refuses the pre-Forge-adoption [logging] keys; remove when declared config
    // migrations (AF #415) rewrite them, or at 1.0, whichever comes first.
    refuse_earlier_logging_keys(raw, config_path)
}

fn refuse_earlier_logging_keys(raw: &RawConfig, config_path: &Path) -> Result<()> {
    // A missing or non-table `[logging]` is left to deserialization, which reports it.
    let Ok(logging) = raw.get_table("logging") else {
        return Ok(());
    };
    let found: Vec<&str> = EARLIER_LOGGING_KEYS
        .into_iter()
        .filter(|key| logging.contains_key(*key))
        .collect();
    if found.is_empty() {
        return Ok(());
    }

    let earlier = EarlierLogging {
        format: string_key(&logging, "format"),
        file: string_key(&logging, "file"),
        enable_rotation: logging
            .get("enable_rotation")
            .and_then(|value| value.clone().into_bool().ok()),
        max_backups: logging
            .get("max_backups")
            .and_then(|value| value.clone().into_uint().ok()),
    };
    let keys = found
        .iter()
        .map(|key| format!("logging.{key}"))
        .collect::<Vec<_>>()
        .join(", ");
    Err(AsterError::config_error(format!(
        "{keys} in '{}' (or ASTER__LOGGING__* overrides) belong to the earlier [logging] shape, \
         which this release no longer reads. Delete them from [logging] (keep `level`) and add \
         the equivalent outputs:\n\n{}\nSee the upgrade checklist in the deployment docs.",
        config_path.display(),
        earlier.outputs_snippet(),
    )))
}

fn string_key(table: &config::Map<String, Value>, key: &str) -> Option<String> {
    table
        .get(key)
        .and_then(|value| value.clone().into_string().ok())
}

/// The earlier `[logging]` values, with the defaults that release applied to missing keys.
struct EarlierLogging {
    format: Option<String>,
    file: Option<String>,
    enable_rotation: Option<bool>,
    max_backups: Option<u64>,
}

impl EarlierLogging {
    /// The earlier release wrote JSON only for exactly `format = "json"` and text for anything
    /// else, `"JSON"` included.
    fn format(&self) -> &'static str {
        if self.format.as_deref() == Some("json") {
            "json"
        } else {
            "text"
        }
    }

    /// The `[[logging.outputs]]` tables that log what the earlier keys did: one console output
    /// when `file` was empty, otherwise one file output in its place (the earlier release wrote
    /// to the file only).
    fn outputs_snippet(&self) -> String {
        let format = self.format();
        let file = self.file.as_deref().map(str::trim).unwrap_or_default();
        let mut snippet = String::from("[[logging.outputs]]\n");
        if file.is_empty() {
            let _ = writeln!(snippet, "kind = \"console\"\nformat = \"{format}\"");
            return snippet;
        }
        let _ = writeln!(
            snippet,
            "kind = \"file\"\npath = {}\nformat = \"{format}\"",
            toml_string(file)
        );
        // The earlier release rotated daily unless `enable_rotation = false`, keeping
        // `max_backups` (default 5) files.
        if self.enable_rotation.unwrap_or(true) {
            snippet.push_str("rotation = \"daily\"\n");
            match self.max_backups.unwrap_or(5) {
                0 => snippet.push_str(
                    "# max_backups = 0 has no equivalent: retention keeps at least 1 file\n",
                ),
                kept => {
                    let _ = writeln!(snippet, "retention = {kept}");
                }
            }
        } else {
            snippet.push_str("rotation = \"never\"\n");
        }
        snippet.push_str(
            "# To keep console output as well, add:\n\
             # [[logging.outputs]]\n\
             # kind = \"console\"\n",
        );
        snippet
    }
}

/// A TOML basic string for `value`, escaping what a path can contain.
fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_owned()).to_string()
}

#[cfg(test)]
mod tests;
