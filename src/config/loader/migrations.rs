//! The `config.toml` keys earlier releases wrote and what replaced them, declared for Forge's
//! config migrations: startup rewrites them in the file (after a backup), and the read-only CLI
//! applies them in memory.

use aster_forge_config::file::migrations::{
    ConfigMigration, ConfigMigrations, LEGACY_LOGGING_OUTPUTS,
};

/// The prefix of the environment overrides (`ASTER__SECTION__KEY`).
pub(super) const ENV_PREFIX: &str = "ASTER";

// TODO(1.0): config.toml keys of AsterYggdrasil releases before the Forge adoption: the flat
// [logging] keys, [config_sync].topic and [rate_limit.write]; remove when every supported
// upgrade starts from a release that writes [[logging.outputs]], no topic and no write tier
// (AF #399).
pub(super) const CONFIG_MIGRATIONS: ConfigMigrations<'static> = ConfigMigrations {
    env_prefix: ENV_PREFIX,
    migrations: &[
        LEGACY_LOGGING_OUTPUTS,
        ConfigMigration::Remove {
            key: &["config_sync", "topic"],
            reason: "the reload channel is derived from the product namespace and the Redis database",
        },
        ConfigMigration::Remove {
            key: &["rate_limit", "write"],
            reason: "the admin API takes the [rate_limit.api] tier",
        },
        // TODO(1.0): auth.mfa_secret_key, generated but never read by any release; remove when
        // the migration history is squashed.
        ConfigMigration::Remove {
            key: &["auth", "mfa_secret_key"],
            reason: "Yggdrasil has no MFA and no release ever read the key",
        },
    ],
};

#[cfg(test)]
mod tests;
