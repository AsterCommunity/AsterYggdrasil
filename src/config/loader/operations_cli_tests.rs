//! Read-only operator loading used by the operations CLI.

use super::*;
use aster_forge_utils::raii::TempDirGuard;

fn root() -> TempDirGuard {
    let root = std::env::temp_dir().join(format!("aster-operator-loader-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    TempDirGuard::new(root, "operator config fixture")
}

fn env(values: &[(&str, &str)]) -> Environment {
    process_environment().source(Some(
        values
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    ))
}

#[test]
fn missing_implicit_config_requires_a_database_override_and_never_creates_files() {
    let root = root();
    let location = ConfigLocation {
        path: root.path().join(DEFAULT_CONFIG_PATH),
        explicit: false,
    };
    for values in [&[][..], &[("ASTER__DATABASE__URL", "   ")][..]] {
        let error = location.load_read_only(None, env(values)).unwrap_err();
        assert!(error.message().contains("does not exist"));
    }
    for url in ["", " \t\n"] {
        let error = location.load_read_only(Some(url), env(&[])).unwrap_err();
        assert!(error.message().contains("--database-url must not be empty"));
    }
    let postgres = "postgres://localhost/example";
    let cfg = location
        .load_read_only(None, env(&[("ASTER__DATABASE__URL", postgres)]))
        .unwrap();
    assert_eq!(
        cfg.database.url.as_ref().and_then(CredentialedUrl::as_url),
        Some(postgres)
    );
    let cfg = location
        .load_read_only(Some("sqlite::memory:"), env(&[]))
        .unwrap();
    assert_eq!(
        cfg.database.url.as_ref().and_then(CredentialedUrl::as_url),
        Some("sqlite::memory:")
    );
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn explicit_missing_or_non_file_config_is_an_error_even_with_an_override() {
    let root = root();
    for location in [
        ConfigLocation::resolve(Some(&root.path().join("absent.toml")), None).unwrap(),
        ConfigLocation::resolve(None, Some(root.path())).unwrap(),
        ConfigLocation::resolve(Some(root.path()), None).unwrap(),
    ] {
        assert!(
            location
                .load_read_only(Some("sqlite::memory:"), env(&[]))
                .is_err()
        );
    }
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn database_precedence_is_flag_then_environment_then_file() {
    let root = root();
    let path = root.path().join("instance.conf");
    let location = ConfigLocation::resolve(Some(&path), None).unwrap();
    let original = "[database]\nurl = \"sqlite://file.db?mode=rw\"\n";
    std::fs::write(&path, original).unwrap();
    let cfg = location.load_read_only(None, env(&[])).unwrap();
    let expected = format!("sqlite://{}?mode=rw", root.path().join("file.db").display());
    assert_eq!(
        cfg.database.url.as_ref().and_then(CredentialedUrl::as_url),
        Some(expected.as_str())
    );
    let cfg = location
        .load_read_only(
            None,
            env(&[("ASTER__DATABASE__URL", "mysql://localhost/from_env")]),
        )
        .unwrap();
    assert_eq!(
        cfg.database.url.as_ref().and_then(CredentialedUrl::as_url),
        Some("mysql://localhost/from_env")
    );
    let cfg = location
        .load_read_only(
            Some("postgres://localhost/from_flag"),
            env(&[("ASTER__DATABASE__URL", "mysql://localhost/from_env")]),
        )
        .unwrap();
    assert_eq!(
        cfg.database.url.as_ref().and_then(CredentialedUrl::as_url),
        Some("postgres://localhost/from_flag")
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn malformed_or_invalid_existing_configuration_is_rejected_without_writes() {
    let root = root();
    let path = root.path().join("instance.toml");
    let location = ConfigLocation::resolve(Some(&path), None).unwrap();
    for original in [
        "[fixture-secret-marker",
        "[server]\nport = \"fixture-secret-marker\"\n",
        "[deployment]\nprofile = \"cluster\"\n",
    ] {
        std::fs::write(&path, original).unwrap();
        let error = location
            .load_read_only(Some("sqlite::memory:"), env(&[]))
            .unwrap_err();
        assert!(!error.message().contains("fixture-secret-marker"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    }
    std::fs::write(&path, "[database]\nurl = \"\"\n").unwrap();
    let error = location.load_read_only(None, env(&[])).unwrap_err();
    assert!(error.message().contains("database URL must not be empty"));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[database]\nurl = \"\"\n"
    );
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

/// The operations CLI reads the configuration the server would and refuses the same samples,
/// from the environment too.
#[test]
fn a_shipped_sample_secret_is_refused_from_the_environment() {
    let root = root();
    let path = root.path().join("config.toml");
    std::fs::write(&path, b"[server]\nport = 3100\n").unwrap();
    let location = ConfigLocation::resolve(Some(&path), None).unwrap();
    let error = location
        .load_read_only(
            Some("sqlite::memory:"),
            env(&[(
                "ASTER__SECRETS__MASTER_KEY",
                "'replace-with-64-hex-characters-from-32-random-bytes'",
            )]),
        )
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("secrets.master_key (ASTER__SECRETS__MASTER_KEY)"),
        "{error}"
    );
    assert!(!error.contains("replace-with"), "{error}");
}
