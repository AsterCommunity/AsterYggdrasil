#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::validate_source_tables;

#[test]
fn a_source_with_unsealed_client_secrets_is_refused_naming_the_fix() {
    let existing = vec![
        "account_profiles".to_owned(),
        aster_yggdrasil_migration::secrets::STAGED.to_owned(),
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
        "contact_verification_tokens",
        "yggdrasil_tokens",
        aster_yggdrasil_migration::secrets::STAGED,
    ] {
        assert!(!order.contains(&gone), "{gone} is not copied");
    }
    let position = |table: &str| order.iter().position(|name| *name == table).unwrap();
    assert!(position("yggdrasil_session_extras") > position("minecraft_profiles"));
    assert!(position("auth_session_extras") > first_product);
}
