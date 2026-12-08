use super::*;
use aster_forge_config::config_migrations::{ConfigMigrationError, migrate_config_content};
use aster_forge_config::environment::EnvironmentKeys;
use std::path::Path;

/// The `[logging]` section of `content`, as the loader reads it.
fn logging(content: &str) -> aster_forge_logging::LoggingConfig {
    let table: toml::Table = toml::from_str(content).unwrap();
    table["logging"].clone().try_into().unwrap()
}

fn migrate(content: &str) -> String {
    migrate_config_content(
        Path::new("config.toml"),
        content,
        &CONFIG_MIGRATIONS,
        |_| false,
    )
    .unwrap()
    .content()
    .to_owned()
}

#[test]
fn the_earlier_generated_logging_section_becomes_one_text_console() {
    let migrated = migrate(
        "[logging]\nlevel = \"info\"\nformat = \"text\"\nfile = \"\"\nenable_rotation = true\nmax_backups = 5\n",
    );
    assert_eq!(
        logging(&migrated),
        aster_forge_logging::LoggingConfig::default()
    );
}

#[test]
fn an_earlier_rotated_json_file_keeps_its_path_and_backups() {
    let migrated = migrate(
        "[logging]\nformat = \"json\"\nfile = \"logs/aster.log\"\nenable_rotation = true\nmax_backups = 7\n",
    );
    let expected: aster_forge_logging::LoggingConfig = toml::from_str(
        "[[outputs]]\nkind = \"file\"\npath = \"logs/aster.log\"\nformat = \"json\"\nrotation = \"daily\"\nretention = 7\n",
    )
    .unwrap();
    assert_eq!(logging(&migrated), expected);
}

#[test]
fn the_config_sync_topic_is_removed() {
    let migrated = migrate(
        "[config_sync]\nbackend = \"disabled\"\nendpoint = \"\"\ntopic = \"aster_yggdrasil.config_reload\"\n",
    );
    assert!(!migrated.contains("topic"), "{migrated}");
    let table: toml::Table = toml::from_str(&migrated).unwrap();
    let config_sync: aster_forge_config::ConfigSyncConfig =
        table["config_sync"].clone().try_into().unwrap();
    assert_eq!(config_sync.backend, "disabled");
}

#[test]
fn the_current_shape_is_left_as_written() {
    let current = "[logging]\nlevel = \"info\"\n\n[[logging.outputs]]\nkind = \"console\"\nformat = \"text\"\n\n[config_sync]\nbackend = \"disabled\"\n";
    let migrated = migrate_config_content(
        Path::new("config.toml"),
        current,
        &CONFIG_MIGRATIONS,
        |_| false,
    )
    .unwrap();
    assert!(migrated.applied().is_empty());
    assert_eq!(migrated.content(), current);
}

#[test]
fn environment_overrides_of_migrated_keys_are_refused() {
    for (name, key) in [
        ("ASTER__CONFIG_SYNC__TOPIC", "config_sync.topic"),
        ("ASTER__LOGGING__FORMAT", "logging.format"),
        // config-rs reads any case and `.` as well as `__`: so does the probe.
        ("aster__logging.max_backups", "logging.max_backups"),
    ] {
        let keys = EnvironmentKeys::from_names(super::super::ENV_PREFIX, [name]);
        let error =
            migrate_config_content(Path::new("config.toml"), "", &CONFIG_MIGRATIONS, |path| {
                keys.sets(path)
            })
            .unwrap_err();
        assert!(
            matches!(&error, ConfigMigrationError::Environment { key: refused, .. } if refused.to_string() == key),
            "{name}: {error}"
        );
    }
}
