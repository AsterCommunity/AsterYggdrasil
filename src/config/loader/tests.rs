use super::load_from_dir;
use crate::utils::paths::{DEFAULT_CONFIG_PATH, DEFAULT_SQLITE_DATABASE_PATH, DEFAULT_TEMP_DIR};
use std::path::{Path, PathBuf};

pub(super) fn make_temp_dir(test_name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "asteryggdrasil-config-loader-{test_name}-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn write(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

/// Expected loaded value for a config path that resolves under the
/// instance root: absolute, because loading must bind paths to the
/// instance root rather than the process working directory.
fn rooted(base: &Path, relative: &str) -> String {
    base.join(relative).to_string_lossy().into_owned()
}

fn rooted_sqlite(base: &Path, relative: &str) -> String {
    format!("sqlite://{}", base.join(relative).to_string_lossy())
}

#[test]
fn config_location_resolves_data_dir_config_file_and_conflicts() {
    use super::ConfigLocation;
    use crate::errors::AsterError;
    use std::path::Path;

    assert!(
        ConfigLocation::resolve(Some(Path::new("a.toml")), Some(Path::new("/srv"))).is_err(),
        "--config-file and --data-dir are mutually exclusive"
    );

    let location = ConfigLocation::resolve(None, Some(Path::new("/srv/ygg"))).unwrap();
    assert_eq!(location.path(), Path::new("/srv/ygg/data/config.toml"));
    assert_eq!(location.base_dir(), Path::new("/srv/ygg"));

    let explicit = ConfigLocation::resolve(Some(Path::new("/srv/ygg/config.toml")), None)
        .expect("explicit config file should resolve");
    assert_eq!(explicit.path(), Path::new("/srv/ygg/config.toml"));
    assert_eq!(explicit.base_dir(), Path::new("/srv/ygg"));

    let data_file = ConfigLocation::resolve(Some(Path::new("/srv/ygg/data/config.toml")), None)
        .expect("data-prefixed explicit file should resolve");
    assert_eq!(
        data_file.base_dir(),
        Path::new("/srv/ygg"),
        "a config living directly in data/ resolves relative values against the instance root"
    );

    let err = ConfigLocation::resolve(Some(Path::new("a.toml")), Some(Path::new("/srv")))
        .expect_err("conflicting inputs should fail");
    assert!(matches!(err, AsterError::ValidationError(_)));
}

#[test]
fn load_at_generates_default_config_under_explicit_data_dir() {
    use super::ConfigLocation;

    let dir = make_temp_dir("explicit-data-dir");
    let location = ConfigLocation::resolve(None, Some(&dir)).unwrap();
    let cfg = super::load_at(&location).unwrap();

    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());
    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert_eq!(cfg.server.temp_dir, rooted(&dir, DEFAULT_TEMP_DIR));

    // A minimal explicit config also loads; relative values bind to the
    // explicit file's parent, independent of the working directory.
    let instance = make_temp_dir("explicit-config-file");
    write(
        &instance.join("custom.toml"),
        br#"[server]
temp_dir = ".tmp"
"#,
    );
    let explicit = ConfigLocation::resolve(Some(&instance.join("custom.toml")), None).unwrap();
    let cfg = super::load_at(&explicit).unwrap();
    assert_eq!(
        cfg.server.temp_dir,
        rooted(&instance, ".tmp"),
        "relative temp dir binds to the explicit config's parent, not the cwd"
    );

    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(instance);
}

#[test]
fn load_at_reads_the_explicit_file_twice_regardless_of_extension() {
    use super::ConfigLocation;

    let instance = make_temp_dir("explicit-non-toml-extension");
    write(
        &instance.join("instance.conf"),
        br#"[database]
url = "sqlite://custom-instance.db?mode=rwc"

[server]
temp_dir = ".tmp"
"#,
    );
    let location = ConfigLocation::resolve(Some(&instance.join("instance.conf")), None).unwrap();

    // First load: the file exists, settings apply.
    let first = super::load_at(&location).unwrap();
    assert_eq!(
        first.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &instance,
            "custom-instance.db?mode=rwc"
        )))
    );

    // Second load (next process start): must read the same file again, not
    // silently fall back to defaults because the extension is unknown.
    let second = super::load_at(&location).unwrap();
    assert_eq!(
        second.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &instance,
            "custom-instance.db?mode=rwc"
        ))),
        "a second load of a non-.toml config file must not fall back to defaults"
    );
    assert_eq!(
        second.server.temp_dir,
        rooted(&instance, ".tmp"),
        "relative values anchor to the explicit file's directory"
    );

    let _ = std::fs::remove_dir_all(instance);
}

#[test]
fn load_creates_default_config_under_data_dir() {
    let dir = make_temp_dir("create-default");

    let cfg = load_from_dir(&dir, None, false).unwrap();
    let generated = std::fs::read_to_string(dir.join(DEFAULT_CONFIG_PATH)).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert_eq!(cfg.server.temp_dir, rooted(&dir, DEFAULT_TEMP_DIR));
    assert_eq!(cfg.texture_storage.backend, "local");
    assert_eq!(cfg.texture_storage.local_root, rooted(&dir, "data/storage"));
    assert_eq!(
        cfg.network_trust.trusted_proxies,
        aster_forge_utils::net::TrustedProxies::default()
    );
    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());
    assert!(generated.contains("# AsterYggdrasil configuration file"));
    assert!(generated.contains("[server]"));
    assert!(generated.contains(r#"url = "sqlite://asteryggdrasil.db?mode=rwc""#));
    assert!(generated.contains(r#"temp_dir = ".tmp""#));
    assert!(generated.contains("[object_storage]"));
    assert!(generated.contains(r#"backend = "local""#));
    assert!(generated.contains(r#"local_root = "storage""#));
    assert!(generated.contains("[object_storage.s3]"));
    assert!(generated.contains("[network_trust]"));
    assert!(generated.contains(r#"trusted_proxies = []"#));
    let default_concurrency = aster_forge_auth::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY;
    assert!(generated.contains(&format!(
        "password_hash_max_concurrency = {default_concurrency}"
    )));
    assert_eq!(cfg.auth.password_hash_max_concurrency, default_concurrency);

    let _ = std::fs::remove_dir_all(dir);
}

/// An Argon2 budget outside Forge's range refuses startup with an error that
/// names the allowed range.
#[test]
fn load_refuses_password_hash_concurrency_outside_forge_range() {
    let dir = make_temp_dir("hash-concurrency");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        b"[auth]\npassword_hash_max_concurrency = 65\n",
    );

    let error = load_from_dir(&dir, None, false).unwrap_err();
    assert!(error.message().contains("1 and 64"), "{}", error.message());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_ignores_root_config_file_and_creates_data_config() {
    let dir = make_temp_dir("legacy-config");
    write(
        &dir.join("config.toml"),
        br#"[database]
url = "sqlite://custom.db?mode=rwc"
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert!(dir.join("config.toml").exists());
    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_ignores_root_sqlite_database_file_for_default_layout() {
    let dir = make_temp_dir("legacy-db");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(&dir, None, false).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert!(dir.join("asteryggdrasil.db").exists());
    assert!(!dir.join(DEFAULT_SQLITE_DATABASE_PATH).exists());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_keeps_existing_data_prefixed_paths_without_double_data() {
    let dir = make_temp_dir("legacy-data-prefixed-values");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[database]
url = "sqlite://data/asteryggdrasil.db?mode=rwc"

[server]
temp_dir = "data/.tmp"

[object_storage]
local_root = "data/storage"
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert_eq!(cfg.server.temp_dir, rooted(&dir, DEFAULT_TEMP_DIR));
    assert_eq!(cfg.texture_storage.local_root, rooted(&dir, "data/storage"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_resolves_relative_object_storage_root_under_config_dir() {
    let dir = make_temp_dir("object-storage-root-relative");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[object_storage]
backend = "local"
local_root = "custom-textures"
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap();

    assert_eq!(cfg.texture_storage.backend, "local");
    assert_eq!(
        cfg.texture_storage.local_root,
        rooted(&dir, "data/custom-textures")
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_accepts_legacy_texture_storage_section() {
    let dir = make_temp_dir("legacy-texture-storage-section");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[texture_storage]
backend = "local"
local_root = "legacy-textures"
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap();

    assert_eq!(cfg.texture_storage.backend, "local");
    assert_eq!(
        cfg.texture_storage.local_root,
        rooted(&dir, "data/legacy-textures")
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_resolves_relative_database_override_under_data_dir() {
    let dir = make_temp_dir("env-db-url-relative");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(&dir, Some("sqlite://custom.db?mode=rwc"), false).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/custom.db?mode=rwc"
        )))
    );
    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());
    assert!(dir.join("asteryggdrasil.db").exists());
    assert!(!dir.join(DEFAULT_SQLITE_DATABASE_PATH).exists());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_keeps_data_prefixed_database_override_without_double_data() {
    let dir = make_temp_dir("env-db-url-legacy-root-relative");

    let cfg = load_from_dir(&dir, Some("sqlite://data/custom.db?mode=rwc"), false).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/custom.db?mode=rwc"
        )))
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_accepts_root_sqlite_database_for_relative_default_override() {
    let dir = make_temp_dir("env-db-url-relative-default");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(&dir, Some("sqlite://asteryggdrasil.db?mode=rwc"), false).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_accepts_root_sqlite_database_for_data_prefixed_default_override() {
    let dir = make_temp_dir("env-db-url-data-prefixed-default");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(
        &dir,
        Some("sqlite://data/asteryggdrasil.db?mode=rwc"),
        false,
    )
    .unwrap();

    assert_eq!(
        cfg.database.url,
        Some(aster_forge_db::DatabaseUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_rejects_relative_paths_outside_base_dir() {
    let dir = make_temp_dir("path-outside-base-dir");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[server]
temp_dir = "../../outside/.tmp"
"#,
    );

    let err = load_from_dir(&dir, None, false).unwrap_err();
    assert!(
        err.to_string()
            .contains("a configured relative path resolves outside the data base directory"),
        "{err}"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_rejects_sqlite_url_outside_base_dir() {
    let dir = make_temp_dir("sqlite-url-outside-base-dir");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[database]
url = "sqlite://../../outside/asteryggdrasil.db?mode=rwc"
"#,
    );

    let err = load_from_dir(&dir, None, false).unwrap_err();
    assert!(
        err.to_string()
            .contains("a configured relative path resolves outside the data base directory"),
        "{err}"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_rejects_zero_rate_limit_values() {
    let dir = make_temp_dir("invalid-rate-limit-zero");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[rate_limit]
enabled = true

[rate_limit.auth]
seconds_per_request = 0
burst_size = 5
"#,
    );

    let err = load_from_dir(&dir, None, false).unwrap_err();
    assert!(err.to_string().contains("invalid value: integer `0`"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn partial_rate_limit_tiers_fill_missing_fields_from_their_own_tier() {
    let dir = make_temp_dir("partial-rate-limit-tiers");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[rate_limit.auth]
seconds_per_request = 3

[rate_limit.write]
burst_size = 4

[rate_limit.api]
seconds_per_request = 7
burst_size = 9
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap();
    let tiers = &cfg.rate_limit;
    // Only the written field changes; the other keeps the tier default
    // (auth burst 5, write 2s), never a generic field default.
    assert_eq!(
        (
            tiers.auth.seconds_per_request.get(),
            tiers.auth.burst_size.get()
        ),
        (3, 5)
    );
    assert_eq!(
        (
            tiers.write.seconds_per_request.get(),
            tiers.write.burst_size.get()
        ),
        (2, 4)
    );
    assert_eq!(
        (
            tiers.api.seconds_per_request.get(),
            tiers.api.burst_size.get()
        ),
        (7, 9)
    );
    assert_eq!(
        (
            tiers.public.seconds_per_request.get(),
            tiers.public.burst_size.get()
        ),
        (1, 30)
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn partial_public_and_api_tiers_keep_their_own_defaults() {
    let dir = make_temp_dir("partial-public-api-rate-limit-tiers");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[rate_limit.public]
burst_size = 7

[rate_limit.api]
seconds_per_request = 4
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap();
    let tiers = &cfg.rate_limit;
    assert_eq!(
        (
            tiers.public.seconds_per_request.get(),
            tiers.public.burst_size.get()
        ),
        (1, 7)
    );
    assert_eq!(
        (
            tiers.api.seconds_per_request.get(),
            tiers.api.burst_size.get()
        ),
        (4, 120)
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn load_rejects_zero_rate_limit_burst_size() {
    let dir = make_temp_dir("invalid-rate-limit-burst-zero");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[rate_limit]
enabled = true

[rate_limit.auth]
seconds_per_request = 1
burst_size = 0
"#,
    );

    let err = load_from_dir(&dir, None, false).unwrap_err();
    assert!(err.to_string().contains("invalid value: integer `0`"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn missing_auth_secrets_are_generated_once_and_persisted_privately() {
    use secrecy::ExposeSecret;
    let dir = make_temp_dir("generated-secrets");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        b"# operator comment\n[server]\nport = 3100\n",
    );

    let first = load_from_dir(&dir, None, false).unwrap();
    let content = std::fs::read_to_string(dir.join(DEFAULT_CONFIG_PATH)).unwrap();
    let key = first
        .auth
        .signature_key_secret_key
        .expose_secret()
        .to_owned();
    assert_eq!(key.len(), 64, "a generated key is 32 random bytes as hex");
    assert!(content.contains(&format!("signature_key_secret_key = \"{key}\"")));
    assert!(content.contains("mfa_secret_key = "));
    assert!(content.contains("# operator comment"), "comments are kept");
    first.auth.signature_key_master_key().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join(DEFAULT_CONFIG_PATH))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "a file holding secrets is private");
    }

    let second = load_from_dir(&dir, None, false).unwrap();
    assert_eq!(second.auth.signature_key_secret_key.expose_secret(), key);
    assert_eq!(
        std::fs::read_to_string(dir.join(DEFAULT_CONFIG_PATH)).unwrap(),
        content,
        "a complete file is never rewritten"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_weak_or_empty_signature_master_key_is_refused_without_echoing_it() {
    let mut config = crate::config::Config::default();
    for (value, expected) in [
        ("short-key", "shorter than 32 bytes"),
        (
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "fewer than 8 distinct",
        ),
        (" 0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c ", "whitespace"),
        ("", "is not set"),
    ] {
        config.auth.signature_key_secret_key = secrecy::SecretString::from(value.to_owned());
        let message = config
            .auth
            .signature_key_master_key()
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("auth.signature_key_secret_key"),
            "{message}"
        );
        assert!(message.contains(expected), "{message}");
        if !value.trim().is_empty() {
            assert!(!message.contains(value.trim()), "{message}");
        }
    }
    assert!(
        crate::config::Config::default()
            .auth
            .signature_key_master_key()
            .is_ok(),
        "the default configuration carries a generated key"
    );
}

#[test]
fn an_existing_signature_master_key_is_never_replaced() {
    use secrecy::ExposeSecret;
    let dir = make_temp_dir("existing-master-key");
    let key = crate::config::TEST_SIGNATURE_KEY_SECRET_KEY;
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        format!("[auth]\nsignature_key_secret_key = \"{key}\"\n").as_bytes(),
    );
    let cfg = load_from_dir(&dir, None, false).unwrap();
    assert_eq!(cfg.auth.signature_key_secret_key.expose_secret(), key);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shipped_example_config_loads() {
    use super::ConfigLocation;

    let instance = make_temp_dir("shipped-example-config");
    write(
        &instance.join("config.toml"),
        include_bytes!("../../../config.example.toml"),
    );
    let location = ConfigLocation::resolve(Some(&instance.join("config.toml")), None).unwrap();
    let config = super::load_at(&location).unwrap();
    assert_eq!(
        config.logging,
        aster_forge_logging::LoggingConfig::default()
    );
    config.auth.signature_key_master_key().unwrap();
    config.auth.verification_master_key().unwrap();

    let _ = std::fs::remove_dir_all(instance);
}

#[test]
fn earlier_logging_keys_and_the_config_sync_topic_are_migrated_at_load() {
    use super::ConfigLocation;

    let instance = make_temp_dir("earlier-config-keys");
    let earlier = br#"[logging]
level = "info"
format = "text"
file = ""
enable_rotation = true
max_backups = 5

[config_sync]
backend = "disabled"
endpoint = ""
topic = "aster_yggdrasil.config_reload"
"#;
    write(&instance.join("config.toml"), earlier);
    let location = ConfigLocation::resolve(Some(&instance.join("config.toml")), None).unwrap();
    let config = super::load_at(&location).expect("the earlier keys should be migrated");
    assert_eq!(
        config.logging,
        aster_forge_logging::LoggingConfig::default()
    );

    let rewritten = std::fs::read_to_string(instance.join("config.toml")).unwrap();
    assert!(rewritten.contains("[[logging.outputs]]"), "{rewritten}");
    assert!(!rewritten.contains("max_backups"), "{rewritten}");
    assert!(!rewritten.contains("topic"), "{rewritten}");
    let backups: Vec<_> = std::fs::read_dir(&instance)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("config.toml.bak-"))
        })
        .collect();
    assert_eq!(
        backups.len(),
        1,
        "one backup of the earlier file: {backups:?}"
    );
    assert_eq!(std::fs::read(&backups[0]).unwrap(), earlier);

    // A second start finds nothing to migrate and writes no further backup.
    super::load_at(&location).expect("the migrated file should load");
    let backup_count = std::fs::read_dir(&instance)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("config.toml.bak-")
        })
        .count();
    assert_eq!(backup_count, 1);

    let _ = std::fs::remove_dir_all(instance);
}

/// Every key-material field of the static config, set through `ASTER__` variables to values
/// config-rs would coerce with `try_parsing` (a leading zero, a boolean word, a number too long
/// for an `i64`), arrives byte for byte; typed fields still parse from the same strings.
#[test]
fn environment_values_reach_key_material_verbatim_and_still_parse_typed_fields() {
    use secrecy::ExposeSecret;

    const LEADING_ZERO: &str = "007123";
    const BOOLEAN_WORD: &str = "TRUE";
    const LONG_NUMBER: &str = "1234567890123456789012345";

    let environment = super::process_environment().source(Some(
        [
            ("ASTER__AUTH__JWT_SECRET", LEADING_ZERO),
            ("ASTER__AUTH__MFA_SECRET_KEY", LONG_NUMBER),
            ("ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY", BOOLEAN_WORD),
            (
                "ASTER__DATABASE__URL__BASE_URL",
                "postgres://db.example/aster",
            ),
            ("ASTER__DATABASE__URL__PASSWORD", LONG_NUMBER),
            (
                "ASTER__CACHE__ENDPOINT__BASE_URL",
                "redis://cache.example:6379/0",
            ),
            ("ASTER__CACHE__ENDPOINT__PASSWORD", LEADING_ZERO),
            (
                "ASTER__CONFIG_SYNC__ENDPOINT__BASE_URL",
                "redis://cache.example:6379/1",
            ),
            ("ASTER__CONFIG_SYNC__ENDPOINT__PASSWORD", BOOLEAN_WORD),
            ("ASTER__SERVER__HOST", LEADING_ZERO),
            ("ASTER__SERVER__PORT", "8081"),
            ("ASTER__AUTH__PASSWORD_HASH_MAX_CONCURRENCY", "3"),
            ("ASTER__RATE_LIMIT__ENABLED", "false"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect(),
    ));
    let config: super::Config = config::Config::builder()
        .add_source(environment)
        .build()
        .unwrap()
        .try_deserialize()
        .unwrap();

    assert_eq!(config.auth.jwt_secret.expose_secret(), LEADING_ZERO);
    assert_eq!(config.auth.mfa_secret_key.expose_secret(), LONG_NUMBER);
    assert_eq!(
        config.texture_storage.s3.secret_access_key.expose_secret(),
        BOOLEAN_WORD
    );
    let Some(aster_forge_db::DatabaseUrl::Credentials { password, .. }) = &config.database.url
    else {
        panic!("the database URL should read as base URL plus credentials");
    };
    assert_eq!(password.as_deref(), Some(LONG_NUMBER));
    let aster_forge_cache::CacheEndpoint::Credentials { password, .. } = &config.cache.endpoint
    else {
        panic!("the cache endpoint should read as base URL plus credentials");
    };
    assert_eq!(password.as_deref(), Some(LEADING_ZERO));
    let aster_forge_config::ConfigSyncEndpoint::Credentials { password, .. } =
        &config.config_sync.endpoint
    else {
        panic!("the config sync endpoint should read as base URL plus credentials");
    };
    assert_eq!(password.as_deref(), Some(BOOLEAN_WORD));

    assert_eq!(config.server.host, LEADING_ZERO);
    assert_eq!(config.server.port, 8081);
    assert_eq!(config.auth.password_hash_max_concurrency.get(), 3);
    assert!(!config.rate_limit.enabled);
}

/// Two variables that set one key refuse the load, naming both and never a value; distinct keys
/// pass (AF #432).
#[test]
fn environment_variables_setting_one_key_twice_are_refused() {
    use aster_forge_config::environment::EnvironmentKeys;

    let colliding = EnvironmentKeys::from_names(
        super::ENV_PREFIX,
        ["ASTER__AUTH__JWT_SECRET", "aster__auth.jwt_secret"],
    );
    let error = super::refuse_environment_collisions(&colliding).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("ASTER__AUTH__JWT_SECRET")
            && message.contains("aster__auth.jwt_secret")
            && message.contains("auth.jwt_secret"),
        "{message}"
    );

    let distinct = EnvironmentKeys::from_names(
        super::ENV_PREFIX,
        ["ASTER__AUTH__JWT_SECRET", "ASTER__SERVER__PORT"],
    );
    super::refuse_environment_collisions(&distinct).unwrap();
}
