//! User profile metadata service.

use chrono::Utc;
use sea_orm::Set;

use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use aster_yggdrasil_model::entities::account_profile;

use super::info::{AvatarAudience, UserProfileInfo, build_profile_info, resolve_gravatar_base_url};
use super::shared::account_and_profile;

fn normalize_display_name(value: &str) -> Result<Option<String>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    if trimmed.chars().count() > 64 {
        return Err(AsterError::validation_error(
            "display name must be 64 characters or fewer",
        ));
    }

    Ok(Some(trimmed.to_string()))
}

/// Loads the display profile of account `user_id`, resolving avatar URLs for the requested
/// audience.
pub async fn get_profile_info<S>(
    state: &S,
    user_id: i64,
    audience: AvatarAudience,
) -> Result<UserProfileInfo>
where
    S: SharedRuntimeState,
{
    let (account, profile) = account_and_profile(state, state.reader_db(), user_id).await?;
    Ok(build_profile_info(
        user_id,
        account.email(),
        Some(&profile),
        audience,
        &resolve_gravatar_base_url(state),
    ))
}

/// Updates the display name after trimming and length validation (empty input clears it, more
/// than 64 characters is rejected); a `None` input only reads the current profile.
pub async fn update_profile<S>(
    state: &S,
    user_id: i64,
    display_name: Option<String>,
) -> Result<UserProfileInfo>
where
    S: SharedRuntimeState,
{
    let (account, existing) = account_and_profile(state, state.writer_db(), user_id).await?;
    let gravatar_base_url = resolve_gravatar_base_url(state);
    let saved = match display_name {
        Some(display_name) => {
            let normalized = normalize_display_name(&display_name)?;
            if existing.display_name == normalized {
                existing
            } else {
                let mut active: account_profile::ActiveModel = existing.into();
                active.display_name = Set(normalized);
                active.updated_at = Set(Utc::now());
                account_profile_repo::update(state.writer_db(), active).await?
            }
        }
        None => existing,
    };
    Ok(build_profile_info(
        user_id,
        account.email(),
        Some(&saved),
        AvatarAudience::SelfUser,
        &gravatar_base_url,
    ))
}
