//! Loader tests: file layout, path anchoring and validation.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::load_from_dir;
use crate::errors::AsterError;
use crate::utils::paths::{DEFAULT_CONFIG_PATH, DEFAULT_SQLITE_DATABASE_PATH, DEFAULT_TEMP_DIR};
use aster_forge_utils::url::CredentialedUrl;
use std::path::{Path, PathBuf};

fn make_temp_dir(test_name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "asteryggdrasil-config-loader-{test_name}-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, content: &[u8]) {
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
    let cfg = super::load_at(&location).unwrap().config;

    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());
    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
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
    let cfg = super::load_at(&explicit).unwrap().config;
    assert_eq!(
        cfg.server.temp_dir,
        rooted(&instance, ".tmp"),
        "relative temp dir binds to the explicit config's parent, not the cwd"
    );

    drop(std::fs::remove_dir_all(dir));
    drop(std::fs::remove_dir_all(instance));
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
    let first = super::load_at(&location).unwrap().config;
    assert_eq!(
        first.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &instance,
            "custom-instance.db?mode=rwc"
        )))
    );

    // Second load (next process start): must read the same file again, not
    // silently fall back to defaults because the extension is unknown.
    let second = super::load_at(&location).unwrap().config;
    assert_eq!(
        second.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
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

    drop(std::fs::remove_dir_all(instance));
}

#[test]
fn load_creates_default_config_under_data_dir() {
    let dir = make_temp_dir("create-default");

    let cfg = load_from_dir(&dir, None, false).unwrap().config;
    let generated = std::fs::read_to_string(dir.join(DEFAULT_CONFIG_PATH)).unwrap();

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert_eq!(cfg.server.temp_dir, rooted(&dir, DEFAULT_TEMP_DIR));
    assert_eq!(cfg.texture_storage.backend, "local");
    assert_eq!(cfg.texture_storage.local_root, rooted(&dir, "data/storage"));
    assert_eq!(
        cfg.network_trust.trusted_proxies,
        crate::config::schema::NetworkTrustConfig::default().trusted_proxies
    );
    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());
    assert!(generated.contains("# AsterYggdrasil configuration file"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join(DEFAULT_CONFIG_PATH))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "the generated config holds secrets and must stay owner-only"
        );
    }
    assert!(generated.contains("[server]"));
    let document = generated.parse::<toml_edit::DocumentMut>().unwrap();
    assert!(
        document
            .get("database")
            .and_then(|database| database.get("url"))
            .is_none(),
        "the generated config leaves the database URL unset, so the instance SQLite file applies"
    );
    assert!(generated.contains(r#"temp_dir = ".tmp""#));
    assert!(generated.contains("[object_storage]"));
    assert!(generated.contains(r#"backend = "local""#));
    assert!(generated.contains(r#"local_root = "storage""#));
    assert!(generated.contains("[object_storage.s3]"));
    assert!(generated.contains("[network_trust]"));
    assert!(generated.contains(r#"trusted_proxies = ["private"]"#));
    let default_concurrency = aster_forge_auth::credentials::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY;
    assert!(generated.contains(&format!(
        "password_hash_max_concurrency = {default_concurrency}"
    )));
    assert_eq!(cfg.auth.password_hash_max_concurrency, default_concurrency);

    drop(std::fs::remove_dir_all(dir));
}

/// The write-back path must never leave a file that holds generated secrets
/// open to group or other users: a permissive mode is tightened again.
#[test]
#[cfg(unix)]
fn load_tightens_a_permissive_config_that_holds_generated_secrets() {
    use std::os::unix::fs::PermissionsExt;

    let dir = make_temp_dir("tighten-permissive");
    let path = dir.join(DEFAULT_CONFIG_PATH);
    load_from_dir(&dir, None, false).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

    load_from_dir(&dir, None, false).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "group and other access must be stripped"
    );

    drop(std::fs::remove_dir_all(dir));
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

    let cfg = load_from_dir(&dir, None, false).unwrap().config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert!(dir.join("config.toml").exists());
    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());

    drop(std::fs::remove_dir_all(dir));
}

#[test]
fn load_ignores_root_sqlite_database_file_for_default_layout() {
    let dir = make_temp_dir("legacy-db");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(&dir, None, false).unwrap().config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert!(dir.join("asteryggdrasil.db").exists());
    assert!(!dir.join(DEFAULT_SQLITE_DATABASE_PATH).exists());

    drop(std::fs::remove_dir_all(dir));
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

    let cfg = load_from_dir(&dir, None, false).unwrap().config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );
    assert_eq!(cfg.server.temp_dir, rooted(&dir, DEFAULT_TEMP_DIR));
    assert_eq!(cfg.texture_storage.local_root, rooted(&dir, "data/storage"));

    drop(std::fs::remove_dir_all(dir));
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

    let cfg = load_from_dir(&dir, None, false).unwrap().config;

    assert_eq!(cfg.texture_storage.backend, "local");
    assert_eq!(
        cfg.texture_storage.local_root,
        rooted(&dir, "data/custom-textures")
    );

    drop(std::fs::remove_dir_all(dir));
}

#[test]
fn load_resolves_relative_database_override_under_data_dir() {
    let dir = make_temp_dir("env-db-url-relative");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(&dir, Some("sqlite://custom.db?mode=rwc"), false)
        .unwrap()
        .config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/custom.db?mode=rwc"
        )))
    );
    assert!(dir.join(DEFAULT_CONFIG_PATH).exists());
    assert!(dir.join("asteryggdrasil.db").exists());
    assert!(!dir.join(DEFAULT_SQLITE_DATABASE_PATH).exists());

    drop(std::fs::remove_dir_all(dir));
}

#[test]
fn load_keeps_data_prefixed_database_override_without_double_data() {
    let dir = make_temp_dir("env-db-url-legacy-root-relative");

    let cfg = load_from_dir(&dir, Some("sqlite://data/custom.db?mode=rwc"), false)
        .unwrap()
        .config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/custom.db?mode=rwc"
        )))
    );

    drop(std::fs::remove_dir_all(dir));
}

#[test]
fn load_accepts_root_sqlite_database_for_relative_default_override() {
    let dir = make_temp_dir("env-db-url-relative-default");
    write(&dir.join("asteryggdrasil.db"), b"legacy");

    let cfg = load_from_dir(&dir, Some("sqlite://asteryggdrasil.db?mode=rwc"), false)
        .unwrap()
        .config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );

    drop(std::fs::remove_dir_all(dir));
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
    .unwrap()
    .config;

    assert_eq!(
        cfg.database.url,
        Some(CredentialedUrl::Url(rooted_sqlite(
            &dir,
            "data/asteryggdrasil.db?mode=rwc"
        )))
    );

    drop(std::fs::remove_dir_all(dir));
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
    assert!(matches!(err, AsterError::ConfigError(_)), "{err:?}");

    // The same file with the value inside the instance root loads.
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[server]
temp_dir = "inside/.tmp"
"#,
    );
    load_from_dir(&dir, None, false).unwrap();

    drop(std::fs::remove_dir_all(dir));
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
    assert!(matches!(err, AsterError::ConfigError(_)), "{err:?}");

    // The same file with the database inside the instance root loads.
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[database]
url = "sqlite://inside/asteryggdrasil.db?mode=rwc"
"#,
    );
    load_from_dir(&dir, None, false).unwrap();

    drop(std::fs::remove_dir_all(dir));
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

    drop(std::fs::remove_dir_all(dir));
}

#[test]
fn partial_rate_limit_tiers_fill_missing_fields_from_their_own_tier() {
    let dir = make_temp_dir("partial-rate-limit-tiers");
    write(
        &dir.join(DEFAULT_CONFIG_PATH),
        br#"[rate_limit.auth]
seconds_per_request = 3

[rate_limit.public]
burst_size = 4

[rate_limit.api]
seconds_per_request = 7
burst_size = 9
"#,
    );

    let cfg = load_from_dir(&dir, None, false).unwrap().config;
    let tiers = &cfg.rate_limit;
    // Only the written field changes; the other keeps the tier default
    // (auth burst 5, public 1s), never a generic field default.
    assert_eq!(
        (
            tiers.auth.seconds_per_request().get(),
            tiers.auth.burst_size().get()
        ),
        (3, 5)
    );
    assert_eq!(
        (
            tiers.public.seconds_per_request().get(),
            tiers.public.burst_size().get()
        ),
        (1, 4)
    );
    assert_eq!(
        (
            tiers.api.seconds_per_request().get(),
            tiers.api.burst_size().get()
        ),
        (7, 9)
    );
    // A tier the file does not name keeps both defaults.
    assert_eq!(
        (
            tiers.yggdrasil_auth.seconds_per_request().get(),
            tiers.yggdrasil_auth.burst_size().get()
        ),
        (1, 20)
    );

    drop(std::fs::remove_dir_all(dir));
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

    let cfg = load_from_dir(&dir, None, false).unwrap().config;
    let tiers = &cfg.rate_limit;
    assert_eq!(
        (
            tiers.public.seconds_per_request().get(),
            tiers.public.burst_size().get()
        ),
        (1, 7)
    );
    assert_eq!(
        (
            tiers.api.seconds_per_request().get(),
            tiers.api.burst_size().get()
        ),
        (4, 120)
    );

    drop(std::fs::remove_dir_all(dir));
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

    drop(std::fs::remove_dir_all(dir));
}

#[test]
fn load_at_writes_every_generated_secret_once_and_keeps_it() {
    use super::ConfigLocation;
    use secrecy::ExposeSecret;

    let instance = make_temp_dir("generated-secrets");
    // An existing file without the secrets, as an older release left it: they are filled in.
    write(&instance.join("config.toml"), b"[server]\nport = 3000\n");
    let location = ConfigLocation::resolve(Some(&instance.join("config.toml")), None).unwrap();

    let first = super::load_at(&location).unwrap().config;
    let written = std::fs::read_to_string(instance.join("config.toml")).unwrap();
    let document = written.parse::<toml_edit::DocumentMut>().unwrap();
    assert_eq!(
        document["secrets"]["master_key"].as_str(),
        Some(first.secrets.master_key.expose_secret()),
        "the generated master key is persisted"
    );
    assert_eq!(
        document["auth"]["jwt_secret"].as_str(),
        Some(first.auth.jwt_secret.expose_secret())
    );
    assert_eq!(document["server"]["port"].as_integer(), Some(3000));

    let second = super::load_at(&location).unwrap().config;
    assert_eq!(
        second.secrets.master_key.expose_secret(),
        first.secrets.master_key.expose_secret(),
        "the next start reads the same key"
    );
    assert_eq!(
        second.auth.jwt_secret.expose_secret(),
        first.auth.jwt_secret.expose_secret()
    );
    assert_eq!(
        std::fs::read_to_string(instance.join("config.toml")).unwrap(),
        written,
        "a complete file is left alone"
    );

    drop(std::fs::remove_dir_all(instance));
}

#[test]
fn the_default_template_leaves_every_generated_secret_to_forge() {
    let template = super::default_config_template().unwrap();
    let document = template.parse::<toml_edit::DocumentMut>().unwrap();
    for secret in super::GENERATED_SECRETS {
        let table = secret
            .table
            .iter()
            .fold(document.as_item(), |item, name| &item[*name]);
        assert!(table.get(secret.key).is_none(), "{}", secret.key);
    }
    assert!(template.starts_with("# AsterYggdrasil configuration file"));
}

#[test]
fn load_at_refuses_a_weak_master_key_naming_the_setting() {
    use super::ConfigLocation;

    let instance = make_temp_dir("weak-master-key");
    write(
        &instance.join("config.toml"),
        format!("[secrets]\nmaster_key = \"{}\"\n", "a".repeat(64)).as_bytes(),
    );
    let location = ConfigLocation::resolve(Some(&instance.join("config.toml")), None).unwrap();

    let error = super::load_at(&location).unwrap_err().to_string();
    assert!(error.contains("secrets.master_key"), "{error}");
    assert!(
        !error.contains(&"a".repeat(64)),
        "the key never shows: {error}"
    );

    drop(std::fs::remove_dir_all(instance));
}

/// Copying the example configuration and starting works: the example ships no secret, and the
/// first start generates each one and writes it back.
#[test]
fn the_example_configuration_starts_and_gets_its_secrets_generated() {
    use super::ConfigLocation;
    use secrecy::ExposeSecret;

    let instance = make_temp_dir("example-config");
    write(
        &instance.join("config.toml"),
        include_bytes!("../../../config.example.toml"),
    );
    let location = ConfigLocation::resolve(Some(&instance.join("config.toml")), None).unwrap();

    let config = super::load_at(&location).unwrap().config;
    let written = std::fs::read_to_string(instance.join("config.toml")).unwrap();
    for value in [
        config.auth.jwt_secret.expose_secret(),
        config.secrets.master_key.expose_secret(),
    ] {
        assert!(!crate::config::secrets::is_published_sample(value));
        assert!(
            written.contains(value),
            "the generated secret is written back"
        );
    }

    drop(std::fs::remove_dir_all(instance));
}

/// A start refuses a configuration file that keeps a shipped sample, the master key's included,
/// naming each setting.
#[test]
fn load_at_refuses_the_shipped_sample_secrets() {
    use super::ConfigLocation;

    let instance = make_temp_dir("sample-secrets");
    write(
        &instance.join("config.toml"),
        b"[auth]\njwt_secret = \"replace-with-a-long-random-secret\"\n\
          [secrets]\nmaster_key = \"replace-with-64-hex-characters-from-32-random-bytes\"\n",
    );
    let location = ConfigLocation::resolve(Some(&instance.join("config.toml")), None).unwrap();

    let error = super::load_at(&location).unwrap_err().to_string();
    assert!(
        error.contains("auth.jwt_secret (ASTER__AUTH__JWT_SECRET)"),
        "{error}"
    );
    assert!(
        error.contains("secrets.master_key (ASTER__SECRETS__MASTER_KEY)"),
        "{error}"
    );
    assert!(!error.contains("replace-with"), "{error}");

    drop(std::fs::remove_dir_all(instance));
}

/// The preset addresses a fresh deployment behind a terminating reverse proxy
/// must trust: RFC 1918, RFC 6598 shared (platform forwarding planes) and RFC
/// 4193 unique local. Everything public stays untrusted, as before.
#[test]
fn a_missing_trusted_proxies_trusts_the_private_preset() {
    use aster_forge_utils::net::TrustedProxies;

    let cfg: crate::config::schema::Config = toml::from_str("").unwrap();
    let proxies = cfg.network_trust.trusted_proxies;
    assert_eq!(
        proxies,
        crate::config::schema::NetworkTrustConfig::default().trusted_proxies
    );
    for ip in [
        "100.64.0.37",
        "fd12::1",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
    ] {
        assert!(
            proxies.contains(ip.parse().unwrap()),
            "{ip} is in the private preset and must be trusted"
        );
    }
    for ip in ["203.0.113.1", "2001:db8::1"] {
        assert!(
            !proxies.contains(ip.parse().unwrap()),
            "{ip} is public and must not be trusted"
        );
    }
    // Equality on TrustedProxies compares the parsed list, so this also pins
    // the preset's exact expansion, keyword or CIDR spelling alike.
    assert_eq!(
        proxies,
        TrustedProxies::parse(&[
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "100.64.0.0/10",
            "fc00::/7",
        ])
        .unwrap()
    );
}

/// An explicit `[]` keeps meaning "trust nobody": the opt-out for deployments
/// on a shared network, VPC or cluster where untrusted peers reach the
/// listener directly.
#[test]
fn an_explicit_empty_trusted_proxies_trusts_nobody() {
    let cfg: crate::config::schema::Config =
        toml::from_str("[network_trust]\ntrusted_proxies = []\n").unwrap();
    let proxies = cfg.network_trust.trusted_proxies;
    for ip in [
        "100.64.0.37",
        "fd12::1",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "203.0.113.1",
        "2001:db8::1",
        "127.0.0.1",
    ] {
        assert!(
            !proxies.contains(ip.parse().unwrap()),
            "an explicit [] trusts nobody, including {ip}"
        );
    }
}

/// An entry the `private` preset already covers is refused at load: it names
/// the same network twice, so the operator must say which one they mean.
#[test]
fn a_private_entry_conflicts_with_a_covered_cidr() {
    let error = toml::from_str::<crate::config::schema::Config>(
        "[network_trust]\ntrusted_proxies = [\"private\", \"10.0.0.0/8\"]\n",
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("covered"),
        "the load error names the covered entry: {error}"
    );
}

/// A misspelled key inside `[network_trust]` refuses the load instead of being ignored: the
/// field is absent, so the omitted-field default (the private preset) would otherwise take
/// effect while the operator believes they wrote an opt-out.
#[test]
fn an_unknown_network_trust_key_refuses_the_configuration() {
    let error =
        toml::from_str::<crate::config::schema::Config>("[network_trust]\ntrusted_proxy = []\n")
            .unwrap_err();
    assert!(
        error.to_string().contains("trusted_proxy"),
        "the load error names the unknown key: {error}"
    );
}
