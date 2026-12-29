//! User profile metadata service.

use aster_forge_db::clock::WaitBound;
use sea_orm::Set;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{DatabaseRuntimeState, RuntimeConfigRuntimeState};
use crate::services::user::account::AccountUser;
use aster_yggdrasil_model::entities::account_profile;

use super::info::{AvatarAudience, UserProfileInfo, build_profile_info, resolve_gravatar_base_url};

fn normalize_display_name(value: &str) -> Result<Option<String>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    if trimmed.chars().count() > 64 {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::UserDisplayNameTooLong,
            "display name must be 64 characters or fewer",
        ));
    }

    Ok(Some(trimmed.to_string()))
}

/// The display profile of one account, with avatar URLs for the requested audience.
pub fn get_profile_info<S: RuntimeConfigRuntimeState>(
    state: &S,
    user: &AccountUser,
    audience: AvatarAudience,
) -> UserProfileInfo {
    build_profile_info(user, audience, &resolve_gravatar_base_url(state))
}

/// Updates the display name after trimming and length validation (empty
/// input clears it, more than 64 characters is rejected); a `None` input is
/// a no-op that only reads the current profile.
pub async fn update_profile<S>(
    state: &S,
    user: &AccountUser,
    display_name: Option<String>,
) -> Result<UserProfileInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let user_id = user.id();
    tracing::debug!(
        user_id,
        display_name_provided = display_name.is_some(),
        "updating user profile"
    );
    let gravatar_base_url = resolve_gravatar_base_url(state);
    let Some(display_name) = display_name else {
        tracing::debug!(user_id, "profile update had no display name changes");
        return Ok(build_profile_info(
            user,
            AvatarAudience::SelfUser,
            &gravatar_base_url,
        ));
    };

    let normalized = normalize_display_name(&display_name)?;
    let current = account_profile_repo::find_by_id(state.writer_db(), user_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(
                AsterErrorCode::UserProfileNotFound,
                format!("profile of user #{user_id}"),
            )
        })?;
    let saved = if current.display_name == normalized {
        tracing::debug!(
            user_id,
            "profile update skipped because display name was unchanged"
        );
        current
    } else {
        let mut active: account_profile::ActiveModel = current.into();
        active.display_name = Set(normalized);
        // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
        active.updated_at = Set(state
            .clock()
            .now_unlocked(WaitBound::RowLocksOf("an account profile update"))?);
        let saved = account_profile_repo::update(state.writer_db(), active).await?;
        tracing::debug!(user_id, "updated user profile");
        saved
    };

    Ok(build_profile_info(
        &AccountUser::new(user.account().clone(), saved)?,
        AvatarAudience::SelfUser,
        &gravatar_base_url,
    ))
}
