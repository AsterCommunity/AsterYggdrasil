//! The `config.toml` keys earlier releases wrote and what replaced them, declared for Forge's
//! config migrations: startup rewrites them in the file (after a backup), and the read-only CLI
//! applies them in memory.

use aster_forge_config::config_migrations::{
    ConfigMigration, ConfigMigrations, LEGACY_LOGGING_OUTPUTS,
};
use config::Config as RawConfig;

// TODO(1.0): config.toml keys of AsterYggdrasil releases before the Forge adoption: the flat
// [logging] keys and [config_sync].topic; remove when every supported upgrade starts from a
// release that writes [[logging.outputs]] and no topic (#399).
pub(super) const CONFIG_MIGRATIONS: ConfigMigrations<'static> = ConfigMigrations {
    env_prefix: "ASTER",
    migrations: &[
        LEGACY_LOGGING_OUTPUTS,
        ConfigMigration::Remove {
            key: &["config_sync", "topic"],
            reason: "the reload channel is derived from the namespace and the Redis database",
        },
    ],
};

/// Whether `environment`, the overrides the loader layers on the file, sets the key the variable
/// `name` (`ASTER__LOGGING__FORMAT`) names. It reads the overrides the way the loader does, so a
/// variable the loader would apply is never missed here.
pub(super) fn environment_sets(environment: &RawConfig, name: &str) -> bool {
    let Some(path) = name
        .strip_prefix(CONFIG_MIGRATIONS.env_prefix)
        .and_then(|rest| rest.strip_prefix("__"))
    else {
        return false;
    };
    let key = path
        .split("__")
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(".");
    environment.get::<config::Value>(&key).is_ok()
}

#[cfg(test)]
mod tests;
