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

