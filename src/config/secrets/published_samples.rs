//! Values the example configuration shipped for the generated secrets. These are meant to be random
//! per deployment, so startup refuses a sample wherever it comes from: the configuration file or the
//! environment.

use crate::config::loader::GENERATED_SECRETS;
use crate::errors::{AsterError, Result};

/// Every value an example configuration (`config.example.toml`) shipped for a generated secret.
/// Only grows: a value once shipped stays refused.
///
/// - `replace-with-a-long-random-secret`: `auth.jwt_secret`, v0.1.0-alpha.1 through
///   v0.1.0-beta.2.
/// - `replace-with-another-long-random-secret`: `auth.mfa_secret_key`, v0.1.0-alpha.1 through
///   v0.1.0-beta.2.
/// - `replace-with-64-hex-characters-from-32-random-bytes`: `secrets.master_key` on `master`
///   after v0.1.0-beta.2 (earlier the signing key's master key in development commits).
/// - `replace-with-other-64-hex-characters`: published in a development commit.
const PUBLISHED_SAMPLES: [&str; 4] = [
    "replace-with-a-long-random-secret",
    "replace-with-another-long-random-secret",
    "replace-with-64-hex-characters-from-32-random-bytes",
    "replace-with-other-64-hex-characters",
];

/// Every generated secret ([`GENERATED_SECRETS`]) as its configuration key, with the variable that
/// sets it.
fn checked_secrets() -> impl Iterator<Item = (String, String)> {
    GENERATED_SECRETS.iter().map(|generated| {
        let path = [generated.table, &[generated.key]].concat();
        (
            path.join("."),
            format!("ASTER__{}", path.join("__").to_uppercase()),
        )
    })
}

/// Whether `value` is a shipped sample, as a file or an environment file may deliver it: with
/// surrounding whitespace or quotes (on one side or both), in any letter case.
pub(crate) fn is_published_sample(value: &str) -> bool {
    let value = value.trim().trim_matches(['"', '\'']).trim();
    PUBLISHED_SAMPLES
        .iter()
        .any(|sample| sample.eq_ignore_ascii_case(value))
}

/// Refuses a merged configuration (the file with the environment over it) whose generated
/// secrets keep a shipped sample, naming every one with its variable and never the value.
///
/// # Errors
///
/// A configuration error listing each secret that keeps a sample.
pub(crate) fn refuse_published_samples(configuration: &config::Config) -> Result<()> {
    let found: Vec<String> = checked_secrets()
        .filter(|(key, _)| {
            configuration
                .get_string(key)
                .is_ok_and(|value| is_published_sample(&value))
        })
        .map(|(key, variable)| format!("{key} ({variable})"))
        .collect();
    if found.is_empty() {
        return Ok(());
    }
    Err(AsterError::config_error(format!(
        "these secrets keep a sample value shipped in config.example.toml: {}; remove it from \
         config.toml or unset the variable; the next start generates a random one; every \
         instance sharing the database needs the same value",
        found.join(", ")
    )))
}

#[cfg(test)]
mod tests;
