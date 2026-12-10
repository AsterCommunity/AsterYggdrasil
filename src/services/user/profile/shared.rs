//! Shared helpers for user profile and avatar services.

use aster_yggdrasil_model::entities::account_profile;

pub(crate) const MAX_AVATAR_DECODE_ALLOC: u64 = 128 * 1024 * 1024;
pub(crate) const AVATAR_SIZE_SM: u32 = 512;
pub(crate) const AVATAR_SIZE_LG: u32 = 1024;

pub(super) fn stored_avatar_prefix(profile: Option<&account_profile::Model>) -> Option<&str> {
    profile
        .and_then(|profile| profile.avatar_key.as_deref())
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty())
}

/// The account `user_id` and its profile row, read on `db`: the standard not-found error when the
/// account is not a live Yggdrasil account.
pub(super) async fn account_and_profile<S: crate::runtime::SharedRuntimeState>(
    state: &S,
    db: &sea_orm::DatabaseConnection,
    user_id: i64,
) -> crate::errors::Result<(aster_forge_auth::accounts::Account, account_profile::Model)> {
    let not_found = || crate::errors::AsterError::record_not_found(format!("user #{user_id}"));
    let account = state
        .accounts()
        .accounts()
        .find_in(db, aster_forge_auth::AccountId::new(user_id))
        .await?
        .ok_or_else(not_found)?;
    let profile = crate::db::repository::account_profile_repo::find_by_id(db, user_id)
        .await?
        .ok_or_else(not_found)?;
    Ok((account, profile))
}
