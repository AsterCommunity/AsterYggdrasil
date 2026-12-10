//! User profile presentation helpers.

use std::collections::HashMap;

use aster_forge_utils::avatar::gravatar_url;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::db::repository::user_profile_repo;
use crate::errors::Result;
use crate::runtime::{DatabaseRuntimeState, RuntimeConfigRuntimeState};
use aster_yggdrasil_model::entities::{user, user_profile};
use aster_yggdrasil_model::types::user::AvatarSource;

use super::shared::{AVATAR_SIZE_LG, AVATAR_SIZE_SM, stored_avatar_prefix};

#[derive(Debug, Clone, Copy)]
/// Selects which avatar endpoint the generated URLs point at.
pub enum AvatarAudience {
    /// The account owner, served through the profile avatar endpoint.
    SelfUser,
    /// Administrators, served through the admin avatars endpoint.
    AdminUser,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Avatar presentation resolved from the stored profile avatar.
pub struct AvatarInfo {
    /// Avatar source (`none`, `gravatar` or `upload`).
    pub source: AvatarSource,
    /// Small avatar URL; `None` when no avatar is available.
    pub url_512: Option<String>,
    /// Large avatar URL; `None` when no avatar is available.
    pub url_1024: Option<String>,
    /// Avatar version used for cache busting; 0 when unset.
    pub version: i32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Display profile attached to user views.
pub struct UserProfileInfo {
    /// Optional user-chosen display name.
    pub display_name: Option<String>,
    /// Resolved avatar presentation.
    pub avatar: AvatarInfo,
}

/// Returns the configured Gravatar base URL, falling back to the default
/// mirror when unset.
pub fn resolve_gravatar_base_url(state: &impl RuntimeConfigRuntimeState) -> String {
    state
        .runtime_config()
        .gravatar_base_url()
        .as_str()
        .to_owned()
}

fn avatar_api_path(user_id: i64, version: i32, size: u32, audience: AvatarAudience) -> String {
    match audience {
        AvatarAudience::SelfUser => format!("/auth/profile/avatar/{size}?v={version}"),
        AvatarAudience::AdminUser => format!("/admin/avatars/users/{user_id}/{size}?v={version}"),
    }
}

fn build_avatar_info(
    user: &user::Model,
    profile: Option<&user_profile::Model>,
    audience: AvatarAudience,
    gravatar_base_url: &str,
) -> AvatarInfo {
    let source = profile
        .map(|profile| profile.avatar_source)
        .unwrap_or(AvatarSource::None);
    let version = profile.map(|profile| profile.avatar_version).unwrap_or(0);

    match source {
        AvatarSource::None => AvatarInfo {
            source,
            url_512: None,
            url_1024: None,
            version,
        },
        AvatarSource::Gravatar => AvatarInfo {
            source,
            url_512: Some(gravatar_url(&user.email, AVATAR_SIZE_SM, gravatar_base_url)),
            url_1024: Some(gravatar_url(&user.email, AVATAR_SIZE_LG, gravatar_base_url)),
            version,
        },
        AvatarSource::Upload => {
            let has_upload = stored_avatar_prefix(profile).is_some();

            AvatarInfo {
                source,
                url_512: has_upload
                    .then(|| avatar_api_path(user.id, version, AVATAR_SIZE_SM, audience)),
                url_1024: has_upload
                    .then(|| avatar_api_path(user.id, version, AVATAR_SIZE_LG, audience)),
                version,
            }
        }
    }
}

/// Assembles the display profile (display name plus avatar URLs for the
/// audience) from an account and its optional profile record.
pub fn build_profile_info(
    user: &user::Model,
    profile: Option<&user_profile::Model>,
    audience: AvatarAudience,
    gravatar_base_url: &str,
) -> UserProfileInfo {
    UserProfileInfo {
        display_name: profile.and_then(|profile| profile.display_name.clone()),
        avatar: build_avatar_info(user, profile, audience, gravatar_base_url),
    }
}

/// Batch-loads profile records for the given accounts and returns a map of
/// user id to display profile, suitable for hydrating listings.
pub async fn get_profile_info_map<S>(
    state: &S,
    users: &[user::Model],
    audience: AvatarAudience,
) -> Result<HashMap<i64, UserProfileInfo>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let user_ids: Vec<i64> = users.iter().map(|user| user.id).collect();
    let profiles = user_profile_repo::find_by_user_ids(state.reader_db(), &user_ids).await?;
    let gravatar_base_url = resolve_gravatar_base_url(state);

    Ok(users
        .iter()
        .map(|user| {
            (
                user.id,
                build_profile_info(user, profiles.get(&user.id), audience, &gravatar_base_url),
            )
        })
        .collect())
}
