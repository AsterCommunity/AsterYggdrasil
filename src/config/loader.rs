//! Configuration loading helpers.

use super::schema::Config;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::utils::paths::{
    DEFAULT_CONFIG_PATH, resolve_config_relative_path, resolve_config_relative_sqlite_url,
};
use aster_forge_config::generated_secrets::{GeneratedSecret, ensure_generated_secrets};
use config::{Config as RawConfig, Environment, File, FileFormat};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The `config.toml` keys earlier releases wrote, declared for Forge's config migrations.
mod migrations;

/// The prefix of the `ASTER__*` environment overrides.
const ENV_PREFIX: &str = "ASTER";

/// One reading of the environment for a read-only load: config-rs takes the overrides from it
/// and Forge's `EnvironmentKeys` answers the config migrations' probe from the same variables,
/// so the two never disagree about what is set.
#[cfg(feature = "operations-cli")]
pub(crate) struct EnvironmentSnapshot(config::Map<String, String>);

#[cfg(feature = "operations-cli")]
impl EnvironmentSnapshot {
    /// The process environment. A variable whose name or value is not valid Unicode is skipped:
    /// config-rs cannot read it either.
    pub(crate) fn from_process() -> Self {
        Self(
            std::env::vars_os()
                .filter_map(|(name, value)| {
                    Some((name.into_string().ok()?, value.into_string().ok()?))
                })
                .collect(),
        )
    }

    /// The given variables only, for tests.
    #[cfg(test)]
    pub(crate) fn from_pairs(values: &[(&str, &str)]) -> Self {
        Self(
            values
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        )
    }

    fn source(&self) -> Environment {
        process_environment().source(Some(self.0.clone()))
    }

    fn keys(&self) -> aster_forge_config::environment::EnvironmentKeys {
        aster_forge_config::environment::EnvironmentKeys::from_names(ENV_PREFIX, self.0.keys())
    }
}

/// Loads the static config for the current working directory, layering
/// `ASTER__*` environment overrides on top of `./data/config.toml`.
pub fn load() -> Result<Config> {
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
        environment: EnvironmentSnapshot,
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
        let environment_keys = environment.keys();
        refuse_environment_collisions(&environment_keys)?;
        let environment = RawConfig::builder()
            .add_source(environment.source())
            .build()
            .map_err(|_| invalid_config())?;
        let env_database_url = environment.get_string("database.url").ok();
        let allow_missing = !self.explicit
            && (database_url.is_some()
                || env_database_url
                    .as_deref()
                    .is_some_and(|url| !url.trim().is_empty()));
        let mut builder = RawConfig::builder();
        // Read the file as the next start will migrate it, without writing. Migration errors
        // name keys and variables, never values.
        let migrated = aster_forge_config::config_migrations::migrate_config_read_only(
            &self.path,
            &migrations::CONFIG_MIGRATIONS,
            |path| environment_keys.sets(path),
        )
        .map_err(|error| AsterError::config_error(error.to_string()))?;
        match migrated {
            // The parser can include raw TOML lines in diagnostics.
            Some(migrated) => {
                builder = builder.add_source(File::from_str(migrated.content(), FileFormat::Toml));
            }
            None if allow_missing => {}
            None => {
                return Err(AsterError::config_error(format!(
                    "configuration file '{}' does not exist; specify --config-file/--data-dir or --database-url",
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
        let cfg: Config = raw.try_deserialize().map_err(|_| invalid_config())?;
        if cfg
            .database
            .url
            .as_ref()
            .and_then(aster_forge_db::DatabaseUrl::as_url)
            .is_some_and(|url| url.trim().is_empty())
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
pub fn load_at(location: &ConfigLocation) -> Result<Config> {
    let env_database_url = std::env::var("ASTER__DATABASE__URL").ok();
    load_from(
        location.path(),
        location.base_dir(),
        env_database_url.as_deref(),
        true,
    )
}

/// Writes the default config file to `<cwd>/data/config.toml` when missing
/// and returns its path, without loading it.
pub fn ensure_default_config_for_current_dir(default: &Config) -> Result<PathBuf> {
    let base_dir = std::env::current_dir()
        .map_aster_err_ctx("failed to resolve current dir", AsterError::config_error)?;
    let config_path = base_dir.join(DEFAULT_CONFIG_PATH);
    ensure_default_config_exists(&config_path, default)?;
    Ok(config_path)
}

fn load_from_dir(
    base_dir: &Path,
    env_database_url: Option<&str>,
    include_env: bool,
) -> Result<Config> {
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
) -> Result<Config> {
    // Sets nothing when the environment is not layered in.
    let environment = if include_env {
        aster_forge_config::environment::EnvironmentKeys::from_process(ENV_PREFIX)
    } else {
        aster_forge_config::environment::EnvironmentKeys::default()
    };
    refuse_environment_collisions(&environment)?;
    migrate_config_file(config_path, &environment)?;
    ensure_default_config_exists(config_path, &Config::default())?;
    // Loading the content the write-back returned (not the file again)
    // guarantees a key generated now is the key persisted.
    let config_content = ensure_generated_auth_secrets(config_path, &environment)?;

    let mut builder =
        RawConfig::builder().add_source(File::from_str(&config_content, FileFormat::Toml));

    if include_env {
        builder = builder.add_source(process_environment());
    } else if let Some(database_url) = env_database_url {
        builder = builder
            .set_override("database.url", database_url)
            .map_aster_err(AsterError::config_error)?;
    }

    let raw = builder.build().map_aster_err(AsterError::config_error)?;

    let cfg = deserialize_config(raw, base_dir, config_path)?;
    eprintln!(
        "[INFO] Configuration loaded from: {}",
        config_path.display()
    );
    Ok(cfg)
}

/// Rewrites the keys earlier releases wrote in `config_path` (after saving a backup), before
/// anything else reads or writes the file. Refuses an environment override of an old key, since
/// overrides are never rewritten.
fn migrate_config_file(
    config_path: &Path,
    environment: &aster_forge_config::environment::EnvironmentKeys,
) -> Result<()> {
    let report = aster_forge_config::config_migrations::migrate_config(
        config_path,
        &migrations::CONFIG_MIGRATIONS,
        |path| environment.sets(path),
        &aster_forge_utils::time::SystemClock,
    )
    .map_err(|error| {
        AsterError::config_error(format!(
            "failed to migrate {}: {error}",
            config_path.display()
        ))
    })?;
    // stderr on purpose: this runs before logging is initialised, so a tracing event would be
    // dropped. The report's Display is the operator's message (keys and files, never values).
    if !report.is_empty() {
        eprintln!("{report}");
    }
    Ok(())
}

/// Refuses `ASTER__` variables that set one key more than once (`ASTER__AUTH__JWT_SECRET` and
/// `aster__auth.jwt_secret`, or a key and a key below it): config-rs applies them in `HashMap`
/// order, so the value it loads would be random (AF #432). The message names the variables and
/// the key, never a value.
fn refuse_environment_collisions(
    keys: &aster_forge_config::environment::EnvironmentKeys,
) -> Result<()> {
    let collisions: Vec<String> = keys
        .collisions()
        .map(|collision| collision.to_string())
        .collect();
    if collisions.is_empty() {
        return Ok(());
    }
    Err(AsterError::config_error(collisions.join("; ")))
}

pub(crate) fn process_environment() -> Environment {
    // No `try_parsing`: it rewrites every value that looks like a bool or a number before
    // serde sees it (`007123` → `7123`, `1.50` → `1.5`), corrupting string fields such as
    // secrets. config-rs still parses a string for a numeric or bool field.
    Environment::with_prefix(ENV_PREFIX).separator("__")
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
    // Static config loads only at startup and in the operator CLI, so the operator reads the
    // loader's full reason; the error's own text hides it.
    .map_err(|error| AsterError::config_error(error.operator_detail().to_string()))
}

fn ensure_default_config_exists(config_path: &Path, default: &Config) -> Result<()> {
    if config_path.exists() {
        return Ok(());
    }

    create_default_config(config_path, default)
}

/// Writes the default file, without the generated `[auth]` secrets (`AuthConfig` never
/// serializes them; [`ensure_generated_auth_secrets`] adds them). It appears complete and
/// private or not at all: a private temporary file is renamed in unless the name is taken. A
/// start that loses that race uses the other start's file.
// TODO(AF #481): hand the template to `ensure_generated_secrets`, which then creates the file.
fn create_default_config(config_path: &Path, default: &Config) -> Result<()> {
    // Spell the default database out so the generated file shows where the data lives.
    let mut default = default.clone();
    default
        .database
        .url
        .get_or_insert_with(|| crate::utils::paths::DEFAULT_CONFIG_SQLITE_DATABASE_URL.into());
    let toml_str = toml::to_string_pretty(&default).map_aster_err(AsterError::config_error)?;

    let content = format!(
        "# AsterYggdrasil configuration file\n\
         # Generated on first startup; edit as needed.\n\
         # Relative paths are resolved against the directory containing this file (default: ./data).\n\
         # This repository is a reusable template; project-specific services can extend these sections.\n\n\
         {toml_str}"
    );

    let parent = match config_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent).map_aster_err_ctx(
        &format!("failed to create config dir '{}'", parent.display()),
        AsterError::config_error,
    )?;

    let write_failed = format!("failed to write {}", config_path.display());
    // Mode `0600` on Unix; on Windows the file inherits the directory's ACL.
    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_aster_err_ctx(&write_failed, AsterError::config_error)?;
    file.write_all(content.as_bytes())
        .and_then(|()| file.as_file().sync_all())
        .map_aster_err_ctx(&write_failed, AsterError::config_error)?;
    match file.persist_noclobber(config_path) {
        Ok(_) => {}
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => {
            return Err(error.error).map_aster_err_ctx(&write_failed, AsterError::config_error);
        }
    }

    eprintln!(
        "[INFO] Default configuration written to: {}",
        config_path.display()
    );
    eprintln!("[INFO] Please review and modify it as needed.");
    Ok(())
}

/// `[auth]` secrets generated on first start. A key the environment supplies is
/// never generated or written back.
const GENERATED_AUTH_SECRETS: [&str; 4] = [
    "jwt_secret",
    "mfa_secret_key",
    "signature_key_secret_key",
    "verification_secret_key",
];

/// Fills missing `[auth]` secrets with generated master keys and persists them
/// through Forge's write-back (atomic, durable, `0600`, refusing links and
/// read-only files), then returns the file's content to load. A key
/// `environment` sets is left out of the file.
fn ensure_generated_auth_secrets(
    config_path: &Path,
    environment: &aster_forge_config::environment::EnvironmentKeys,
) -> Result<String> {
    let generate = || {
        aster_forge_crypto::MasterKey::generate()
            .expose_secret()
            .to_owned()
    };
    let secrets = GENERATED_AUTH_SECRETS.map(|key| GeneratedSecret {
        table: &["auth"],
        key,
        generate: &generate,
    });
    let report = ensure_generated_secrets(config_path, &secrets, |path| environment.sets(path))
        .map_err(|error| {
            AsterError::config_error(format!(
                "failed to persist generated secrets: {error}; fix the configuration file \
             before starting"
            ))
        })?;
    // stderr on purpose: this runs before logging is initialised. The report's Display names
    // keys and files, never values.
    if !report.is_empty() {
        eprintln!("{report}");
    }
    if !report.written().is_empty() {
        eprintln!(
            "[INFO] Back up {} together with the database",
            config_path.display()
        );
    }
    Ok(report.content().to_owned())
}

fn resolve_loaded_paths(base_dir: &Path, config_path: &Path, cfg: &mut Config) -> Result<()> {
    let config_dir = config_path.parent().unwrap_or(base_dir);

    cfg.server.temp_dir = absolutize_against_instance_root(
        base_dir,
        resolve_config_relative_path(
            "server.temp_dir",
            base_dir,
            config_dir,
            &cfg.server.temp_dir,
        )?,
    );
    cfg.texture_storage.local_root = absolutize_against_instance_root(
        base_dir,
        resolve_config_relative_path(
            "object_storage.local_root",
            base_dir,
            config_dir,
            &cfg.texture_storage.local_root,
        )?,
    );
    for (setting, dir) in [
        ("frontend.app_dir", &mut cfg.frontend.app_dir),
        ("frontend.landing_dir", &mut cfg.frontend.landing_dir),
    ] {
        if !dir.trim().is_empty() {
            *dir = absolutize_against_instance_root(
                base_dir,
                resolve_config_relative_path(setting, base_dir, config_dir, dir)?,
            );
        }
    }
    // The default SQLite database lives under the instance root like a configured one, so it
    // is filled in before relative SQLite paths are anchored.
    let url = cfg
        .database
        .url
        .get_or_insert_with(|| crate::utils::paths::DEFAULT_CONFIG_SQLITE_DATABASE_URL.into());
    if let aster_forge_db::DatabaseUrl::Url(raw) = url {
        let resolved = resolve_config_relative_sqlite_url(base_dir, config_dir, raw)?;
        *url = absolutize_sqlite_url(base_dir, resolved).into();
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
mod generated_secrets_tests;
#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "operations-cli"))]
mod operations_cli_tests;
