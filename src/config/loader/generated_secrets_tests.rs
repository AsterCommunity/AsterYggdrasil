//! First starts and upgrades of the generated `[auth]` secrets in `config.toml`.

use super::tests::make_temp_dir;
use super::{
    ENV_PREFIX, GENERATED_AUTH_SECRETS, ensure_default_config_exists,
    ensure_generated_auth_secrets, load_from_dir,
};
use crate::config::Config;
use crate::utils::paths::DEFAULT_CONFIG_PATH;
use aster_forge_config::environment::EnvironmentKeys;
use secrecy::ExposeSecret as _;

fn stored_secret(content: &str, key: &str) -> Option<String> {
    let table: toml::Table = content.parse().unwrap();
    Some(table.get("auth")?.get(key)?.as_str()?.to_owned())
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn the_default_template_is_private_and_holds_no_secret() {
    let dir = make_temp_dir("default-template");
    let path = dir.join(DEFAULT_CONFIG_PATH);
    ensure_default_config_exists(&path, &Config::default()).unwrap();

    let content = std::fs::read_to_string(&path).unwrap();
    for key in GENERATED_AUTH_SECRETS {
        assert_eq!(stored_secret(&content, key), None, "{key}");
    }
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_first_start_writes_every_secret_into_a_private_file() {
    let dir = make_temp_dir("first-start-secrets");
    let config = load_from_dir(&dir, None, false).unwrap();

    let path = dir.join(DEFAULT_CONFIG_PATH);
    let content = std::fs::read_to_string(&path).unwrap();
    for (key, loaded) in GENERATED_AUTH_SECRETS.iter().zip([
        &config.auth.jwt_secret,
        &config.auth.mfa_secret_key,
        &config.auth.signature_key_secret_key,
        &config.auth.verification_secret_key,
    ]) {
        assert_eq!(
            stored_secret(&content, key).as_deref(),
            Some(loaded.expose_secret()),
            "{key}"
        );
    }
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_first_start_leaves_a_secret_the_environment_supplies_out_of_the_file() {
    let dir = make_temp_dir("first-start-environment");
    let path = dir.join(DEFAULT_CONFIG_PATH);
    let environment =
        EnvironmentKeys::from_names(ENV_PREFIX, ["ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY"]);
    ensure_default_config_exists(&path, &Config::default()).unwrap();
    let content = ensure_generated_auth_secrets(&path, &environment).unwrap();

    assert_eq!(content, std::fs::read_to_string(&path).unwrap());
    for key in GENERATED_AUTH_SECRETS {
        assert_eq!(
            stored_secret(&content, key).is_some(),
            key != "signature_key_secret_key",
            "{key}"
        );
    }

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn concurrent_first_starts_agree_on_every_secret() {
    const STARTS: usize = 8;
    let dir = make_temp_dir("concurrent-first-starts");
    let barrier = std::sync::Barrier::new(STARTS);
    let secrets = std::thread::scope(|scope| {
        let starts: Vec<_> = (0..STARTS)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    let auth = load_from_dir(&dir, None, false).unwrap().auth;
                    [
                        auth.jwt_secret,
                        auth.mfa_secret_key,
                        auth.signature_key_secret_key,
                        auth.verification_secret_key,
                    ]
                    .map(|secret| secret.expose_secret().to_owned())
                })
            })
            .collect();
        starts
            .into_iter()
            .map(|start| start.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(secrets.iter().all(|start| *start == secrets[0]));

    let _ = std::fs::remove_dir_all(dir);
}

/// v0.1.0-beta.2 wrote `config.toml` with the process umask and two secrets. The upgrade adds
/// the missing ones, which makes the file private, and keeps the stored values.
#[cfg(unix)]
#[test]
fn an_upgrade_makes_an_earlier_releases_file_private_and_keeps_its_secrets() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = make_temp_dir("upgrade-permissions");
    let path = dir.join(DEFAULT_CONFIG_PATH);
    let jwt = "stored-jwt-secret-of-an-earlier-release";
    let mfa = "stored-mfa-secret-of-an-earlier-release";
    super::tests::write(
        &path,
        format!("[auth]\njwt_secret = \"{jwt}\"\nmfa_secret_key = \"{mfa}\"\n").as_bytes(),
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

    let config = load_from_dir(&dir, None, false).unwrap();
    assert_eq!(config.auth.jwt_secret.expose_secret(), jwt);
    assert_eq!(config.auth.mfa_secret_key.expose_secret(), mfa);
    config.auth.signature_key_master_key().unwrap();
    assert_eq!(mode(&path), 0o600);

    let _ = std::fs::remove_dir_all(dir);
}
