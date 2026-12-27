//! Configuration loading helpers.

use super::schema::Config;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::utils::paths::{
    DEFAULT_CONFIG_PATH, resolve_config_relative_path, resolve_config_relative_sqlite_url,
};
use aster_forge_config::file::environment::EnvironmentKeys;
use aster_forge_config::file::generated_secrets::{GeneratedSecret, ensure_generated_secrets};
use aster_forge_utils::url::CredentialedUrl;
use config::{Config as RawConfig, Environment, File, FileFormat};
use std::path::{Path, PathBuf};
use toml_edit::DocumentMut;

mod migrations;

/// A configuration loaded for the server: the validated config and the notes
/// the configuration file work produced, which `Logging::init` emits.
#[derive(Debug)]
pub struct LoadedConfig {
    /// The validated configuration.
    pub config: Config,
    /// What the file migrations did, for the log.
    pub notes: aster_forge_logging::StartupNotes,
}

/// Loads the static config for the current working directory, layering
/// `ASTER__*` environment overrides on top of `./data/config.toml`.
pub fn load() -> Result<LoadedConfig> {
    let base_dir = std::env::current_dir()
        .map_aster_err_ctx("failed to resolve current dir", AsterError::config_error)?;
    let env_database_url = std::env::var("ASTER__DATABASE__URL").ok();
    load_from_dir(&base_dir, env_database_url.as_deref(), true)
}

/// Resolved configuration file location, mirroring the AsterDrive CLI contract:
/// `--config-file` names the file directly, `--data-dir` points at the
/// instance data directory, and neither falls back to the current directory.
#[derive(Debug, Clone)]
pub struct ConfigLocation {
    path: PathBuf,
    #[cfg(feature = "operations-cli")]
    explicit: bool,
}

impl ConfigLocation {
    /// Resolves the location from mutually exclusive CLI inputs; relative
    /// paths are anchored to the current working directory.
    pub fn resolve(config_file: Option<&Path>, data_dir: Option<&Path>) -> Result<Self> {
        let cwd = std::env::current_dir()
            .map_aster_err_ctx("failed to resolve current dir", AsterError::config_error)?;
        let path = match (config_file, data_dir) {
            (Some(_), Some(_)) => {
                return Err(AsterError::validation_error(
                    "use either --config-file or --data-dir",
                ));
            }
            (Some(path), None) => path.to_path_buf(),
            (None, Some(dir)) => dir.join(DEFAULT_CONFIG_PATH),
            (None, None) => PathBuf::from(DEFAULT_CONFIG_PATH),
        };
        Ok(Self {
            #[cfg(feature = "operations-cli")]
            explicit: config_file.is_some() || data_dir.is_some(),
            path: if path.is_absolute() {
                path
            } else {
                cwd.join(path)
            },
        })
    }

    /// Loads an existing instance without creating or backfilling any files.
    /// An implicit location may be absent when a database override is supplied.
    #[cfg(feature = "operations-cli")]
    pub(crate) fn load_read_only(
        &self,
        database_url: Option<&str>,
        environment: Environment,
    ) -> Result<Config> {
        if database_url.is_some_and(|url| url.trim().is_empty()) {
            return Err(AsterError::validation_error(
                "--database-url must not be empty",
            ));
        }
        let invalid_config = || {
            AsterError::config_error(format!(
                "invalid configuration in '{}' or environment overrides",
                self.path.display(),
            ))
        };
        let environment = RawConfig::builder()
            .add_source(environment)
            .build()
            .map_err(|_| invalid_config())?;
        let env_database_url = environment.get_string("database.url").ok();
        let allow_missing = !self.explicit
            && (database_url.is_some()
                || env_database_url
                    .as_deref()
                    .is_some_and(|url| !url.trim().is_empty()));
        let mut builder = RawConfig::builder();
        match std::fs::metadata(&self.path) {
            Ok(metadata) if metadata.is_file() => {
                let keys = aster_forge_config::file::environment::EnvironmentKeys::from_process(
                    migrations::ENV_PREFIX,
                );
                // The next start applies these migrations to the file; this
                // read-only load applies them in memory and leaves it alone.
                let migrated = aster_forge_config::file::migrations::migrate_config_read_only(
                    &self.path,
                    &migrations::CONFIG_MIGRATIONS,
                    |path| keys.sets(path),
                )
                .map_err(|error| AsterError::config_error(error.to_string()))?;
                let content = migrated.content.unwrap_or_default();
                // The parser can include raw TOML lines in diagnostics.
                builder = builder.add_source(File::from_str(&content, FileFormat::Toml));
            }
            Err(error) if allow_missing && error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(AsterError::config_error(format!(
                    "configuration file '{}' does not exist; specify --config-file/--data-dir or --database-url",
                    self.path.display(),
                )));
            }
            Err(error) => {
                return Err(AsterError::config_error(format!(
                    "cannot access configuration file '{}': {error}",
                    self.path.display(),
                )));
            }
            Ok(_) => {
                return Err(AsterError::config_error(format!(
                    "configuration path '{}' is not a file",
                    self.path.display(),
                )));
            }
        }
        builder = builder.add_source(environment);
        if let Some(url) = database_url {
            builder = builder
                .set_override("database.url", url)
                .map_aster_err(AsterError::config_error)?;
        }
        let raw = builder.build().map_err(|_| invalid_config())?;
        crate::config::secrets::refuse_published_samples(&raw)?;
        let cfg: Config = raw.try_deserialize().map_err(|_| invalid_config())?;
        if cfg
            .database
            .url
            .as_ref()
            .is_some_and(CredentialedUrl::is_blank)
        {
            return Err(AsterError::config_error("database URL must not be empty"));
        }
        validate_config(cfg, self.base_dir(), &self.path)
    }

    /// The resolved config file path, always absolute.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Instance root: the directory that relative config values (temp dir,
    /// sqlite url, storage root) resolve against. A config living directly in
    /// a `data` directory treats that directory's parent as the instance root,
    /// so `data/config.toml` and `--config-file data/config.toml` behave the
    /// same.
    pub(crate) fn base_dir(&self) -> &Path {
        let parent = self.path.parent().unwrap_or(Path::new("/"));
        if parent.file_name().is_some_and(|name| name == "data") {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        }
    }
}

/// Loads configuration from a CLI-resolved location, generating the default
/// file on first startup exactly like the implicit path does.
pub fn load_at(location: &ConfigLocation) -> Result<LoadedConfig> {
    let env_database_url = std::env::var("ASTER__DATABASE__URL").ok();
    load_from(
        location.path(),
        location.base_dir(),
        env_database_url.as_deref(),
        true,
    )
}

fn load_from_dir(
    base_dir: &Path,
    env_database_url: Option<&str>,
    include_env: bool,
) -> Result<LoadedConfig> {
    load_from(
        &base_dir.join(DEFAULT_CONFIG_PATH),
        base_dir,
        env_database_url,
        include_env,
    )
}

fn load_from(
    config_path: &Path,
    base_dir: &Path,
    env_database_url: Option<&str>,
    include_env: bool,
) -> Result<LoadedConfig> {
    let environment = include_env.then(|| EnvironmentKeys::from_process(migrations::ENV_PREFIX));
    let env_sets_key = |path: &[&str]| environment.as_ref().is_some_and(|keys| keys.sets(path));
    let notes = aster_forge_config::file::migrations::migrate_config(
        config_path,
        &migrations::CONFIG_MIGRATIONS,
        env_sets_key,
        &aster_forge_utils::time::SystemClock,
    )
    .map_err(|error| AsterError::config_error(error.to_string()))?;
    // Creates the file from the default configuration on first start and fills in every missing
    // secret; the content it returns is the file's, so a key generated now is the one persisted.
    let (content, notes) = ensure_generated_secrets(
        config_path,
        GENERATED_SECRETS,
        &default_config_template()?,
        env_sets_key,
        notes,
    )
    .map_err(|error| AsterError::config_error(error.to_string()))?
    .into_parts();

    let mut builder = RawConfig::builder().add_source(File::from_str(&content, FileFormat::Toml));

    if include_env {
        builder = builder.add_source(process_environment());
    } else if let Some(database_url) = env_database_url {
        builder = builder
            .set_override("database.url", database_url)
            .map_aster_err(AsterError::config_error)?;
    }

    let raw = builder.build().map_aster_err(AsterError::config_error)?;
    crate::config::secrets::refuse_published_samples(&raw)?;

    let config = deserialize_config(raw, base_dir, config_path)?;
    let mut notes = notes;
    notes.info(format!(
        "configuration loaded from {}",
        config_path.display()
    ));
    Ok(LoadedConfig { config, notes })
}

pub(crate) fn process_environment() -> Environment {
    Environment::with_prefix("ASTER")
        .separator("__")
        .try_parsing(true)
}

fn deserialize_config(raw: RawConfig, base_dir: &Path, config_path: &Path) -> Result<Config> {
    let cfg = raw
        .try_deserialize()
        .map_aster_err(AsterError::config_error)?;
    validate_config(cfg, base_dir, config_path)
}

fn validate_config(mut cfg: Config, base_dir: &Path, config_path: &Path) -> Result<Config> {
    // Forge runs generated section validation and then the root
    // cross-section validation; keep that sequence out of this file.
    aster_forge_config::load_config(|| {
        resolve_loaded_paths(base_dir, config_path, &mut cfg)?;
        Ok::<_, AsterError>(cfg)
    })
    .map_aster_err(AsterError::config_error)
}

/// The secrets generated on first start and written to the configuration file, unless the
/// environment sets them: the JWT signing secret, and the master key the product secrets are
/// sealed with. Every instance sharing a database needs the same values.
pub(super) const GENERATED_SECRETS: &[GeneratedSecret<'static>] = &[
    GeneratedSecret {
        table: &["auth"],
        key: "jwt_secret",
        generate: crate::config::AuthConfig::generate_secret,
    },
    GeneratedSecret {
        table: &[crate::config::secrets::MASTER_KEY_PATH[0]],
        key: crate::config::secrets::MASTER_KEY_PATH[1],
        generate: crate::config::secrets::generate_master_key,
    },
];

/// The configuration file written on first start: the default configuration with its comments,
/// without the generated secrets, which Forge adds. The trusted-proxy default is written as the
/// `private` keyword, not the CIDRs it expands to, so the template names the setting the
/// operator overrides.
fn default_config_template() -> Result<String> {
    let defaults =
        toml::to_string_pretty(&Config::default()).map_aster_err(AsterError::config_error)?;
    let mut document = defaults
        .parse::<DocumentMut>()
        .map_aster_err(AsterError::config_error)?;
    for secret in GENERATED_SECRETS {
        let mut table: &mut dyn toml_edit::TableLike = document.as_table_mut();
        for name in secret.table {
            let Some(inner) = table
                .get_mut(name)
                .and_then(toml_edit::Item::as_table_like_mut)
            else {
                return Err(AsterError::config_error(format!(
                    "the default configuration has no [{name}] table"
                )));
            };
            table = inner;
        }
        table.remove(secret.key);
    }
    let Some(network_trust) = document
        .get_mut("network_trust")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Err(AsterError::config_error(
            "the default configuration has no [network_trust] table",
        ));
    };
    let mut proxies = toml_edit::Array::new();
    proxies.push(crate::config::schema::TRUSTED_PROXIES_PRIVATE_KEYWORD);
    network_trust.insert("trusted_proxies", toml_edit::value(proxies));
    Ok(format!(
        "# AsterYggdrasil configuration file\n\
         # Generated on first startup; edit as needed.\n\
         # Relative paths are resolved against the directory containing this file (default: ./data).\n\
         # This repository is a reusable template; project-specific services can extend these sections.\n\n\
         {document}"
    ))
}

fn resolve_loaded_paths(base_dir: &Path, config_path: &Path, cfg: &mut Config) -> Result<()> {
    let config_dir = config_path.parent().unwrap_or(base_dir);

    cfg.server.temp_dir = absolutize_against_instance_root(
        base_dir,
        resolve_config_relative_path(base_dir, config_dir, &cfg.server.temp_dir)?,
    );
    cfg.texture_storage.local_root = absolutize_against_instance_root(
        base_dir,
        resolve_config_relative_path(base_dir, config_dir, &cfg.texture_storage.local_root)?,
    );
    for dir in [&mut cfg.frontend.app_dir, &mut cfg.frontend.landing_dir] {
        if !dir.trim().is_empty() {
            *dir = absolutize_against_instance_root(
                base_dir,
                resolve_config_relative_path(base_dir, config_dir, dir)?,
            );
        }
    }
    // A section without a URL is the instance's SQLite file, anchored here like
    // a configured one.
    let url = cfg
        .database
        .url
        .get_or_insert_with(|| crate::utils::paths::DEFAULT_CONFIG_SQLITE_DATABASE_URL.into());
    if let CredentialedUrl::Url(url) = url {
        let resolved = resolve_config_relative_sqlite_url(base_dir, config_dir, url)?;
        *url = absolutize_sqlite_url(base_dir, resolved);
    }
    Ok(())
}

/// Binds a resolved config path to the instance root instead of leaving it as
/// a cwd-relative string: consumers turn these values into filesystem paths
/// directly, so an explicit `--config-file` must not depend on the launch
/// directory. Absolute values (including empty sentinels) pass through.
fn absolutize_against_instance_root(base_dir: &Path, value: String) -> String {
    let path = Path::new(&value);
    if value.is_empty() || path.is_absolute() {
        return value;
    }
    base_dir.join(path).to_string_lossy().into_owned()
}

/// Absolute variant for file-backed sqlite URLs: the path component anchors to
/// the instance root, the query string is preserved verbatim.
fn absolutize_sqlite_url(base_dir: &Path, url: String) -> String {
    let Some(path_and_query) = url.strip_prefix("sqlite://") else {
        return url;
    };
    let (raw_path, query) = path_and_query
        .split_once('?')
        .map_or((path_and_query, None), |(p, q)| (p, Some(q)));
    if raw_path.is_empty() || raw_path == ":memory:" {
        // Memory databases have no file to anchor; joining them to the
        // instance root would silently turn them into on-disk files.
        return url;
    }
    let absolute = absolutize_against_instance_root(base_dir, raw_path.to_string());
    match query {
        Some(query) => format!("sqlite://{absolute}?{query}"),
        None => format!("sqlite://{absolute}"),
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "operations-cli"))]
mod operations_cli_tests;
