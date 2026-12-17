use super::{PUBLISHED_SAMPLES, checked_secrets, is_published_sample, refuse_published_samples};
use crate::config::loader::process_environment;

/// The secrets checked, spelled out: one that drops out of the check fails here.
const CHECKED_SECRETS: [(&str, &str); 3] = [
    ("auth.jwt_secret", "ASTER__AUTH__JWT_SECRET"),
    ("auth.mfa_secret_key", "ASTER__AUTH__MFA_SECRET_KEY"),
    ("secrets.master_key", "ASTER__SECRETS__MASTER_KEY"),
];

/// A merged configuration as the loader builds one: `file` (TOML) with `variables` over it.
fn merged(file: &str, variables: &[(&str, &str)]) -> config::Config {
    config::Config::builder()
        .add_source(config::File::from_str(file, config::FileFormat::Toml))
        .add_source(
            process_environment().source(Some(
                variables
                    .iter()
                    .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                    .collect(),
            )),
        )
        .build()
        .unwrap()
}

/// `key = value` under its table, as a configuration file writes it.
fn file_with(key: &str, value: &str) -> String {
    let (table, name) = key.split_once('.').unwrap();
    let mut file = toml::Table::new();
    file.insert(
        table.to_owned(),
        toml::Value::Table(toml::Table::from_iter([(
            name.to_owned(),
            toml::Value::String(value.to_owned()),
        )])),
    );
    file.to_string()
}

/// The refusal never shows a sample, in any letter case.
fn assert_no_sample(message: &str) {
    let lowercase = message.to_lowercase();
    for sample in PUBLISHED_SAMPLES {
        assert!(!lowercase.contains(sample), "{message}");
    }
}

#[test]
fn every_generated_secret_is_checked_by_its_key_and_variable() {
    let checked: Vec<(String, String)> = checked_secrets().collect();
    let expected = CHECKED_SECRETS.map(|(key, variable)| (key.to_owned(), variable.to_owned()));
    assert_eq!(checked, expected);
}

#[test]
fn every_secret_with_a_sample_is_refused_from_the_file_and_the_environment() {
    for (key, variable) in CHECKED_SECRETS {
        for sample in PUBLISHED_SAMPLES {
            for configuration in [
                merged(&file_with(key, sample), &[]),
                merged("", &[(variable, sample)]),
            ] {
                let message = refuse_published_samples(&configuration)
                    .unwrap_err()
                    .to_string();
                assert!(
                    message.contains(&format!("{key} ({variable})")),
                    "{message}"
                );
                assert!(message.contains("remove it from config.toml"), "{message}");
                assert_no_sample(&message);
            }
        }
    }
}

#[test]
fn quotes_whitespace_and_letter_case_do_not_hide_a_sample() {
    for sample in PUBLISHED_SAMPLES {
        let upper = sample.to_uppercase();
        for spelling in [
            format!("\"{sample}\""),
            format!("'{sample}'"),
            format!("\"{sample}"),
            format!("{sample}'"),
            format!("  {sample}\t"),
            format!(" ' {sample} ' "),
            upper.clone(),
            format!("\"{upper}\""),
        ] {
            assert!(is_published_sample(&spelling), "{spelling:?}");
            let configuration = merged("", &[("ASTER__AUTH__JWT_SECRET", &spelling)]);
            assert!(
                refuse_published_samples(&configuration).is_err(),
                "{spelling:?}"
            );
        }
    }
}

#[test]
fn one_refusal_names_every_secret_with_a_sample() {
    let configuration = merged(
        &format!(
            "[auth]\njwt_secret = \"{}\"\n[secrets]\nmaster_key = \"{}\"\n",
            PUBLISHED_SAMPLES[0], PUBLISHED_SAMPLES[2]
        ),
        &[("ASTER__AUTH__MFA_SECRET_KEY", PUBLISHED_SAMPLES[1])],
    );
    let message = refuse_published_samples(&configuration)
        .unwrap_err()
        .to_string();
    for (key, variable) in CHECKED_SECRETS {
        assert!(
            message.contains(&format!("{key} ({variable})")),
            "{message}"
        );
    }
    assert_no_sample(&message);
}

#[test]
fn own_values_pass() {
    let own = "f3a91c0e5b7d24869c1e0a3b5d7f9e2c4a6b8d0e1f3a5c7e9b2d4f6a8c0e2b4d";
    let configuration = merged(
        &format!(
            "[auth]\njwt_secret = \"{own}\"\nmfa_secret_key = \"{own}\"\n[secrets]\nmaster_key = \
             \"{own}\"\n"
        ),
        &[],
    );
    refuse_published_samples(&configuration).unwrap();
    // A value that only contains a sample is someone's own value.
    assert!(!is_published_sample(
        "my-replace-with-a-long-random-secret-2"
    ));
    // A real value in the environment replaces a sample in the file.
    let overridden = merged(
        &file_with("auth.jwt_secret", PUBLISHED_SAMPLES[0]),
        &[("ASTER__AUTH__JWT_SECRET", own)],
    );
    refuse_published_samples(&overridden).unwrap();
}
