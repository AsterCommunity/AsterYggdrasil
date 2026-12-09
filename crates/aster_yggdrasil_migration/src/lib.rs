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

mod canonical_logins;
mod coordination;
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
mod m20261128_000001_require_canonical_logins;
mod m20261129_000001_texture_assets_and_blobs;
mod m20261130_000001_wardrobe_item_fingerprints;
mod m20261201_000001_texture_search_indexes;
mod m20261207_000001_require_canonical_public_ids;
mod m20261208_000001_import_forge_runtime_leases;
mod m20261208_000002_import_forge_scheduled_tasks;
mod m20261208_000003_import_forge_system_config;
mod m20261208_000004_import_forge_mail_outbox;
mod m20261208_000005_import_forge_audit_logs;
mod m20261208_000006_end_integer_subject_sessions;
mod m20261209_000001_confirmed_email_ownership;
mod m20261209_000002_canonical_logins;
mod m20261209_000003_player_name_keys;
mod player_names;
#[cfg(test)]
mod test_support;
pub mod texture_search;
mod time;

pub use coordination::{
    MIGRATION_LOCK_NAMESPACE, database_migration_lock_options, forge_migrations,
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
            Box::new(m20261128_000001_require_canonical_logins::Migration),
            Box::new(m20261129_000001_texture_assets_and_blobs::Migration),
            Box::new(m20261130_000001_wardrobe_item_fingerprints::Migration),
            Box::new(m20261201_000001_texture_search_indexes::Migration),
            Box::new(m20261207_000001_require_canonical_public_ids::Migration),
            Box::new(m20261208_000001_import_forge_runtime_leases::Migration),
            Box::new(m20261208_000002_import_forge_scheduled_tasks::Migration),
            Box::new(m20261208_000003_import_forge_system_config::Migration),
            Box::new(m20261208_000004_import_forge_mail_outbox::Migration),
            Box::new(m20261208_000005_import_forge_audit_logs::Migration),
            Box::new(m20261208_000006_end_integer_subject_sessions::Migration),
            Box::new(m20261209_000001_confirmed_email_ownership::Migration),
            Box::new(m20261209_000002_canonical_logins::Migration),
            Box::new(m20261209_000003_player_name_keys::Migration),
        ]
    }
}
