//! AsterYggdrasil database migrations.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::unreachable,
        clippy::expect_used,
        clippy::panic,
        clippy::unimplemented,
        clippy::todo
    )
)]

pub use sea_orm_migration::prelude::*;

/// Synthetic legacy-shape rows of the pre-adoption schema, for upgrade fixtures (this
/// crate's adoption tests under `cfg(test)`, and the application's upgrade tests behind the
/// `test-support` feature).
#[cfg(any(test, feature = "test-support"))]
pub mod adoption_fixture;

#[cfg(test)]
mod account_adoption_tests;
mod coordination;
#[cfg(test)]
mod infra_adoption_tests;
mod legacy_users;
mod m20260606_000001_foundation_schema;
mod m20260615_000001_yggdrasil_profiles;
mod m20260615_000002_minecraft_textures;
mod m20260615_000003_passkeys;
mod m20260616_000001_yggdrasil_token_temporary_invalidation;
mod m20260618_000001_auth_email_registration_and_invitations;
mod m20260618_000002_add_user_must_change_password;
mod m20260618_000003_audit_log_activity_indexes;
mod m20260618_000004_texture_library_metadata;
mod m20260618_000005_operator_scopes;
mod m20260618_000006_texture_library_review;
mod m20260618_000007_texture_library_reports;
mod m20260619_000001_cursor_pagination_indexes;
mod m20260620_000001_yggdrasil_session_forward_servers;
mod m20260620_000002_user_bans;
mod m20260626_000001_runtime_leases;
mod m20260626_000002_background_task_dedupe_key;
mod m20260626_000003_scheduled_tasks;
mod m20260626_000004_widen_mail_outbox_template_code;
mod m20261126_000001_namespace_permission_ids;
mod m20261129_000001_texture_assets_and_blobs;
mod m20261130_000001_wardrobe_item_fingerprints;
mod m20261201_000001_texture_search_indexes;
mod m20261209_000001_byte_exact_identifiers;
mod m20261210_000001_import_system_config;
mod m20261210_000002_discard_runtime_leases;
mod m20261210_000003_import_scheduled_tasks;
mod m20261210_000004_import_mail_outbox;
mod m20261210_000005_import_audit_logs;
mod m20261210_000006_legacy_maintenance_settings;
mod m20261210_000007_import_background_tasks;
mod m20261211_000001_lowercase_usernames;
mod m20261211_000002_import_accounts;
mod m20261211_000003_discard_short_lived_auth_state;
mod m20261211_000004_reshape_users;
mod m20261211_000005_session_extras;
mod m20261211_000006_import_external_identities;
mod m20261211_000007_external_auth_provider_policy;
mod m20261211_000008_drop_external_auth_operator_scope;
mod m20261212_000001_mail_only_switches;
mod m20261212_000002_stage_sealed_settings;
mod m20261212_000003_player_name_keys;
mod m20261220_000001_seal_client_tokens;
mod m20261220_000002_remove_texture_visibility;
mod m20261228_000001_user_groups;
mod m20261230_000001_cors_origins_array;
mod m20261230_000002_texture_moderation_evidence;
mod m20261230_000003_user_ban_reason_text;
mod m20261230_000004_drop_profile_texture_model;
mod player_names;
pub mod secrets;
#[cfg(test)]
mod test_support;
pub mod texture_search;
mod time;
mod upgrade_preflight;

pub use coordination::{
    MIGRATION_LOCK_NAMESPACE, MigrateError, database_migration_lock_options, forge_migrations,
};

/// Entry point for running the Yggdrasil schema migrations: [`Migrator::run`] at startup.
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20260606_000001_foundation_schema::Migration),
            Box::new(m20260615_000001_yggdrasil_profiles::Migration),
            Box::new(m20260615_000002_minecraft_textures::Migration),
            Box::new(m20260615_000003_passkeys::Migration),
            Box::new(m20260616_000001_yggdrasil_token_temporary_invalidation::Migration),
            Box::new(m20260618_000001_auth_email_registration_and_invitations::Migration),
            Box::new(m20260618_000002_add_user_must_change_password::Migration),
            Box::new(m20260618_000003_audit_log_activity_indexes::Migration),
            Box::new(m20260618_000004_texture_library_metadata::Migration),
            Box::new(m20260618_000005_operator_scopes::Migration),
            Box::new(m20260618_000006_texture_library_review::Migration),
            Box::new(m20260618_000007_texture_library_reports::Migration),
            Box::new(m20260619_000001_cursor_pagination_indexes::Migration),
            Box::new(m20260620_000001_yggdrasil_session_forward_servers::Migration),
            Box::new(m20260620_000002_user_bans::Migration),
            Box::new(m20260626_000001_runtime_leases::Migration),
            Box::new(m20260626_000002_background_task_dedupe_key::Migration),
            Box::new(m20260626_000003_scheduled_tasks::Migration),
            Box::new(m20260626_000004_widen_mail_outbox_template_code::Migration),
            Box::new(m20261126_000001_namespace_permission_ids::Migration),
            Box::new(m20261129_000001_texture_assets_and_blobs::Migration),
            Box::new(m20261130_000001_wardrobe_item_fingerprints::Migration),
            Box::new(m20261201_000001_texture_search_indexes::Migration),
            Box::new(m20261209_000001_byte_exact_identifiers::Migration),
            Box::new(m20261210_000001_import_system_config::Migration),
            Box::new(m20261210_000002_discard_runtime_leases::Migration),
            Box::new(m20261210_000003_import_scheduled_tasks::Migration),
            Box::new(m20261210_000004_import_mail_outbox::Migration),
            Box::new(m20261210_000005_import_audit_logs::Migration),
            Box::new(m20261210_000006_legacy_maintenance_settings::Migration),
            Box::new(m20261210_000007_import_background_tasks::Migration),
            Box::new(m20261211_000001_lowercase_usernames::Migration),
            Box::new(m20261211_000002_import_accounts::Migration),
            Box::new(m20261211_000003_discard_short_lived_auth_state::Migration),
            Box::new(m20261211_000004_reshape_users::Migration),
            Box::new(m20261211_000005_session_extras::Migration),
            Box::new(m20261211_000006_import_external_identities::Migration),
            Box::new(m20261211_000007_external_auth_provider_policy::Migration),
            Box::new(m20261211_000008_drop_external_auth_operator_scope::Migration),
            Box::new(m20261212_000001_mail_only_switches::Migration),
            Box::new(m20261212_000002_stage_sealed_settings::Migration),
            Box::new(m20261212_000003_player_name_keys::Migration),
            Box::new(m20261220_000001_seal_client_tokens::Migration),
            Box::new(m20261220_000002_remove_texture_visibility::Migration),
            Box::new(m20261228_000001_user_groups::Migration),
            Box::new(m20261230_000001_cors_origins_array::Migration),
            Box::new(m20261230_000002_texture_moderation_evidence::Migration),
            Box::new(m20261230_000003_user_ban_reason_text::Migration),
            Box::new(m20261230_000004_drop_profile_texture_model::Migration),
        ]
    }
}
