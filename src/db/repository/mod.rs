//! Repository module exports.

pub mod audit_log_repo;
pub mod auth_session_repo;
pub mod background_task_repo;
pub mod contact_verification_token_repo;
pub mod external_auth_email_verification_flow_repo;
pub mod external_auth_identity_repo;
pub mod external_auth_login_flow_repo;
pub mod external_auth_provider_repo;
pub mod minecraft_profile_repo;
pub mod minecraft_profile_texture_repo;
pub mod minecraft_texture_repo;
pub mod minecraft_texture_report_repo;
pub mod minecraft_texture_tag_repo;
pub mod passkey_repo;
pub mod texture_blob_repo;
pub mod texture_library_round_repo;
mod texture_search;
pub mod user_ban_repo;
pub mod user_invitation_repo;
pub mod user_operator_scope_repo;
pub mod user_profile_repo;
pub mod user_repo;
pub mod wardrobe_item_repo;
pub mod yggdrasil_session_forward_server_repo;
pub mod yggdrasil_token_repo;

/// The row a locking read found, for repository functions that report absence as `None`. The
/// lock itself lasts until the caller's transaction ends.
// TODO(AF #373): use LockedOne::into_option
pub(crate) fn locked_row<M>(locked: aster_forge_db::lock::LockedOne<'_, M>) -> Option<M> {
    match locked {
        aster_forge_db::lock::LockedOne::Found(row) => Some(row.into_row()),
        aster_forge_db::lock::LockedOne::Absent => None,
    }
}
