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

#[test]
fn the_product_table_plan_covers_the_entity_surface_exactly() {
    use aster_yggdrasil_model::entities::{
        account_profile, auth_session_extra, external_auth_provider, minecraft_profile,
        minecraft_profile_texture, minecraft_texture, minecraft_texture_report,
        minecraft_texture_tag, minecraft_texture_tag_binding, passkey, texture_blob,
        texture_library_round, user_ban, user_ban_event, user_operator_scope, wardrobe_item,
        yggdrasil_session_extra, yggdrasil_session_forward_server,
    };
    use sea_orm::EntityName;

    // FIXME: ⚠️ When adding an entity, add it to this list and to `PRODUCT_TABLE_ORDER`.
    // The migration that creates the table is already covered by
    // `tests/test_schema_drift.rs`; this list only pins the copy plan to the entity surface.
    let entity_tables: std::collections::BTreeSet<&str> = [
        account_profile::Entity.default().table_name(),
        auth_session_extra::Entity.default().table_name(),
        external_auth_provider::Entity.default().table_name(),
        minecraft_profile::Entity.default().table_name(),
        minecraft_profile_texture::Entity.default().table_name(),
        minecraft_texture::Entity.default().table_name(),
        minecraft_texture_report::Entity.default().table_name(),
        minecraft_texture_tag::Entity.default().table_name(),
        minecraft_texture_tag_binding::Entity.default().table_name(),
        passkey::Entity.default().table_name(),
        texture_blob::Entity.default().table_name(),
        texture_library_round::Entity.default().table_name(),
        user_ban::Entity.default().table_name(),
        user_ban_event::Entity.default().table_name(),
        user_operator_scope::Entity.default().table_name(),
        wardrobe_item::Entity.default().table_name(),
        yggdrasil_session_extra::Entity.default().table_name(),
        yggdrasil_session_forward_server::Entity
            .default()
            .table_name(),
    ]
    .into_iter()
    .collect();

    let plan_tables: std::collections::BTreeSet<&str> =
        super::PRODUCT_TABLE_ORDER.iter().copied().collect();
    let missing_from_plan: Vec<_> = entity_tables.difference(&plan_tables).collect();
    let stale_plan_entries: Vec<_> = plan_tables.difference(&entity_tables).collect();
    assert!(
        missing_from_plan.is_empty() && stale_plan_entries.is_empty(),
        "PRODUCT_TABLE_ORDER and the SeaORM entity surface diverged: \
         missing_from_plan={missing_from_plan:?}, stale_plan_entries={stale_plan_entries:?}"
    );
}
