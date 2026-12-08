use super::*;
use aster_forge_config::config_migrations::{ConfigMigrationError, migrate_config_content};
use std::path::Path;

fn environment(values: &[(&str, &str)]) -> RawConfig {
    RawConfig::builder()
        .add_source(
            super::super::process_environment().source(Some(
                values
                    .iter()
                    .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                    .collect(),
            )),
        )
        .build()
        .unwrap()
}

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
fn environment_overrides_of_removed_keys_are_refused() {
    for (name, value) in [
        ("ASTER__CONFIG_SYNC__TOPIC", "anything"),
        ("ASTER__LOGGING__FORMAT", "json"),
    ] {
        let overrides = environment(&[(name, value)]);
        let error = migrate_config_content(
            Path::new("config.toml"),
            "",
            &CONFIG_MIGRATIONS,
            |variable| environment_sets(&overrides, variable),
        )
        .unwrap_err();
        assert!(
            matches!(&error, ConfigMigrationError::Environment { name: refused, .. } if refused == name),
            "{name}: {error}"
        );
    }
}

#[test]
fn environment_sets_reads_only_the_named_key() {
    let overrides = environment(&[("ASTER__LOGGING__LEVEL", "debug")]);
    assert!(environment_sets(&overrides, "ASTER__LOGGING__LEVEL"));
    assert!(!environment_sets(&overrides, "ASTER__LOGGING__FORMAT"));
    assert!(!environment_sets(&overrides, "OTHER__LOGGING__LEVEL"));
}
