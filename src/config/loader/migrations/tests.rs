use std::path::PathBuf;

use super::CONFIG_MIGRATIONS;

fn temp_config(content: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "asteryggdrasil-config-migrations-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(&path, content).unwrap();
    (dir, path)
}

/// A file an earlier release wrote loses `[config_sync].topic` and gets
/// `[[logging.outputs]]` for its flat logging keys; the rewrite is backed up.
#[test]
fn an_earlier_release_file_is_migrated_with_a_backup() {
    let (dir, path) = temp_config(
        "[config_sync]\nbackend = \"disabled\"\ntopic = \"aster_yggdrasil.config_reload\"\n\n\
         [logging]\nlevel = \"info\"\nformat = \"text\"\n",
    );
    let notes = aster_forge_config::file::migrations::migrate_config(
        &path,
        &CONFIG_MIGRATIONS,
        |_| false,
        &aster_forge_utils::time::SystemClock,
    )
    .unwrap();
    drop(notes);
    let migrated = std::fs::read_to_string(&path).unwrap();
    assert!(!migrated.contains("topic"), "{migrated}");
    assert!(migrated.contains("backend = \"disabled\""), "{migrated}");
    let config: crate::config::Config = toml::from_str(&migrated).unwrap();
    assert_eq!(
        config.config_sync.backend,
        aster_forge_config::system::ConfigSyncBackend::Disabled
    );
    let backups = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
        .count();
    assert_eq!(backups, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

/// An environment variable that still sets the removed key refuses startup.
#[test]
fn an_environment_variable_for_a_removed_key_is_refused() {
    let (dir, path) = temp_config("[config_sync]\nbackend = \"disabled\"\n");
    let error = aster_forge_config::file::migrations::migrate_config(
        &path,
        &CONFIG_MIGRATIONS,
        |key| key == ["config_sync", "topic"],
        &aster_forge_utils::time::SystemClock,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("ASTER__CONFIG_SYNC__TOPIC"),
        "{error}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A file that still has the dropped `[rate_limit.write]` tier loses it, keeps the other tiers,
/// and loads.
#[test]
fn the_dropped_write_tier_is_removed_and_the_file_loads() {
    let (dir, path) = temp_config(
        "[rate_limit]\nenabled = true\n\n[rate_limit.api]\nburst_size = 200\n\n\
         [rate_limit.write]\nseconds_per_request = 2\nburst_size = 10\n",
    );
    let notes = aster_forge_config::file::migrations::migrate_config(
        &path,
        &CONFIG_MIGRATIONS,
        |_| false,
        &aster_forge_utils::time::SystemClock,
    )
    .unwrap();
    drop(notes);
    let migrated = std::fs::read_to_string(&path).unwrap();
    assert!(!migrated.contains("write"), "{migrated}");
    let config: crate::config::Config = toml::from_str(&migrated).unwrap();
    assert!(config.rate_limit.enabled);
    assert_eq!(config.rate_limit.api.burst_size().get(), 200);
    std::fs::remove_dir_all(dir).unwrap();
}

/// An environment variable that still sets the dropped tier refuses startup.
#[test]
fn an_environment_variable_for_the_write_tier_is_refused() {
    let (dir, path) = temp_config("[rate_limit]\nenabled = true\n");
    let error = aster_forge_config::file::migrations::migrate_config(
        &path,
        &CONFIG_MIGRATIONS,
        |key| key == ["rate_limit", "write"],
        &aster_forge_utils::time::SystemClock,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("ASTER__RATE_LIMIT__WRITE"),
        "{error}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A file that still has the unused `auth.mfa_secret_key` loses it, keeps the other keys,
/// and loads.
#[test]
fn the_unused_mfa_secret_key_is_removed_and_the_file_loads() {
    let (dir, path) = temp_config(
        "[auth]\njwt_secret = \"some-long-random-secret\"\nmfa_secret_key = \"another-one\"\n",
    );
    let notes = aster_forge_config::file::migrations::migrate_config(
        &path,
        &CONFIG_MIGRATIONS,
        |_| false,
        &aster_forge_utils::time::SystemClock,
    )
    .unwrap();
    drop(notes);
    let migrated = std::fs::read_to_string(&path).unwrap();
    assert!(!migrated.contains("mfa_secret_key"), "{migrated}");
    assert!(migrated.contains("jwt_secret"), "{migrated}");
    use secrecy::ExposeSecret as _;
    let config: crate::config::Config = toml::from_str(&migrated).unwrap();
    assert_eq!(
        config.auth.jwt_secret.expose_secret(),
        "some-long-random-secret"
    );
    let backups = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
        .count();
    assert_eq!(backups, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

/// An environment variable that still sets the removed secret refuses startup.
#[test]
fn an_environment_variable_for_the_mfa_secret_key_is_refused() {
    let (dir, path) = temp_config("[auth]\njwt_secret = \"some-long-random-secret\"\n");
    let error = aster_forge_config::file::migrations::migrate_config(
        &path,
        &CONFIG_MIGRATIONS,
        |key| key == ["auth", "mfa_secret_key"],
        &aster_forge_utils::time::SystemClock,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("ASTER__AUTH__MFA_SECRET_KEY"),
        "{error}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
