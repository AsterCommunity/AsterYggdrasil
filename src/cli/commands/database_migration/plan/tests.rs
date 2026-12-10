use super::validate_source_tables;

#[test]
fn a_source_with_unsealed_client_secrets_is_refused_naming_the_fix() {
    let existing = vec![
        "account_profiles".to_owned(),
        aster_yggdrasil_migration::provider_secrets::STAGED.to_owned(),
    ];

    let error = validate_source_tables(&["account_profiles"], &existing)
        .unwrap_err()
        .to_string();

    assert!(error.contains("unsealed"), "{error}");
    assert!(error.contains("secrets.master_key"), "{error}");
}

#[test]
fn the_copy_starts_with_forge_tables_and_never_copies_the_staging_table() {
    let order = super::copy_table_order().unwrap();
    let first_product = order
        .iter()
        .position(|table| *table == "account_profiles")
        .unwrap();
    assert!(
        order[..first_product]
            .iter()
            .all(|table| table.starts_with("aster_forge_")),
        "{order:?}"
    );
    assert!(order.contains(&"aster_forge_auth_accounts"));
    for gone in [
        "users",
        "user_profiles",
        "external_auth_identities",
        aster_yggdrasil_migration::provider_secrets::STAGED,
    ] {
        assert!(!order.contains(&gone), "{gone} is not copied");
    }
}
