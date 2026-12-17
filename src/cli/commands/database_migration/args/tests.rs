use super::parse_master_key;

#[test]
fn a_shipped_sample_master_key_is_refused_by_its_argument_name() {
    for sample in [
        "replace-with-64-hex-characters-from-32-random-bytes",
        " \"REPLACE-WITH-64-HEX-CHARACTERS-FROM-32-RANDOM-BYTES\" ",
        "replace-with-a-long-random-secret",
    ] {
        let error = parse_master_key(sample).unwrap_err();
        assert!(
            error.contains("--master-key (ASTER_CLI_MASTER_KEY)"),
            "{error}"
        );
        assert!(!error.to_lowercase().contains("replace-with"), "{error}");
    }
}

#[test]
fn an_own_master_key_is_accepted() {
    parse_master_key("f3a91c0e5b7d24869c1e0a3b5d7f9e2c4a6b8d0e1f3a5c7e9b2d4f6a8c0e2b4d").unwrap();
}
