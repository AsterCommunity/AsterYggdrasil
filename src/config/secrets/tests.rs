use super::SecretsConfig;

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The section read the way the loader reads `config.toml` (the `config` crate over the TOML
/// text), so an error is the one an operator sees. `toml::from_str`'s own error quotes the
/// offending source line, which the loader never shows.
fn parse(master_key: &str) -> Result<SecretsConfig, config::ConfigError> {
    config::Config::builder()
        .add_source(config::File::from_str(
            &format!("master_key = {master_key:?}\n"),
            config::FileFormat::Toml,
        ))
        .build()?
        .try_deserialize()
}

#[test]
fn a_valid_key_round_trips_and_never_shows_in_debug_output() {
    let config = parse(KEY).unwrap();
    assert_eq!(config.master_key.expose_secret(), KEY);
    assert_eq!(
        toml::to_string(&config).unwrap(),
        format!("master_key = {KEY:?}\n")
    );
    assert!(!format!("{config:?}").contains(KEY));
}

#[test]
fn a_weak_padded_or_short_key_is_refused_naming_the_setting() {
    for (key, problem) in [
        (format!(" {KEY}"), "whitespace"),
        ("a".repeat(64), "distinct"),
        ("0123456789abcdef".to_owned(), "shorter"),
    ] {
        let error = parse(&key).unwrap_err().to_string();
        // Forge's serde impl reports the problem; the config layer names the key.
        assert!(error.contains("master_key"), "{error}");
        assert!(error.contains("invalid master key"), "{error}");
        assert!(error.contains(problem), "{problem}: {error}");
        assert!(!error.contains(&key), "the key never shows: {error}");
    }
}

#[test]
fn every_default_is_a_fresh_valid_key() {
    let (first, second) = (SecretsConfig::default(), SecretsConfig::default());
    assert_ne!(
        first.master_key.expose_secret(),
        second.master_key.expose_secret()
    );
    assert!(aster_forge_crypto::MasterKey::new(first.master_key.expose_secret()).is_ok());
}
