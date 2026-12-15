//! The signed-in user's view and the credential input policies shared by the local flows.

use aster_forge_auth::credentials::{NewPasswordError, PasswordRejected};

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::user_operator_scope_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{
    DatabaseRuntimeState, PermissionRegistryRuntimeState, RuntimeConfigRuntimeState,
};
use crate::services::user::account::AccountUser;
use crate::services::user::profile::{self, AvatarAudience, AvatarInfo, UserProfileInfo};

use aster_yggdrasil_model::types::{
    permission::PermissionId, user::AvatarSource, user::UserRole, user::UserStatus,
};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Authenticated-user view returned by login, registration, and `/me`
/// endpoints. Never includes credential material.
pub struct AuthUserInfo {
    /// Local user id.
    pub id: i64,
    /// Unique login username (4-16 ASCII letters/digits/`_`/`-`).
    pub username: String,
    /// Normalized account email.
    pub email: String,
    /// Whether the account email has been verified.
    pub email_verified: bool,
    /// New email awaiting verification during an email change; `None` when no
    /// change is in flight.
    pub pending_email: Option<String>,
    /// Account role (User, Operator, Admin).
    pub role: UserRole,
    /// Operator-only scope grants; empty for non-operator accounts unless
    /// explicitly loaded.
    pub operator_scopes: Vec<PermissionId>,
    /// Account status (active, disabled, pending activation).
    pub status: UserStatus,
    /// Whether the account must change its password before normal use.
    pub must_change_password: bool,
    /// Display name and avatar for the self audience; left at defaults by
    /// constructors that skip the profile lookup.
    pub profile: UserProfileInfo,
}

impl AuthUserInfo {
    /// The view of `user` with `profile` and `operator_scopes`.
    fn of(
        user: &AccountUser,
        operator_scopes: Vec<PermissionId>,
        profile: UserProfileInfo,
    ) -> Self {
        Self {
            id: user.id(),
            username: user.username().to_owned(),
            email: user.email().to_owned(),
            email_verified: user.email_verified(),
            // The email change flow keeps a pending address in Forge's verification store;
            // the view does not read it yet.
            pending_email: None,
            role: user.role(),
            operator_scopes,
            status: user.user_status(),
            must_change_password: user.must_change_password(),
            profile,
        }
    }
}

fn default_user_profile_info() -> UserProfileInfo {
    UserProfileInfo {
        display_name: None,
        avatar: AvatarInfo {
            source: AvatarSource::None,
            url_512: None,
            url_1024: None,
            version: 0,
        },
    }
}

/// Builds the full auth user view: profile info for the self audience
/// (display name + avatar) and operator scopes when the user is an operator.
pub async fn auth_user_info<S>(state: &S, user: &AccountUser) -> Result<AuthUserInfo>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let profile = profile::get_profile_info(state, user, AvatarAudience::SelfUser);
    let operator_scopes = auth_user_operator_scopes(state, user).await?;
    Ok(AuthUserInfo::of(user, operator_scopes, profile))
}

/// Builds the auth user view without the avatar URLs; `profile` stays at
/// its default placeholder. Only operator scopes are loaded.
pub async fn auth_request_user_info<S>(state: &S, user: &AccountUser) -> Result<AuthUserInfo>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState,
{
    let operator_scopes = auth_user_operator_scopes(state, user).await?;
    Ok(AuthUserInfo::of(
        user,
        operator_scopes,
        default_user_profile_info(),
    ))
}

async fn auth_user_operator_scopes<S>(state: &S, user: &AccountUser) -> Result<Vec<PermissionId>>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState,
{
    if user.role() != UserRole::Operator {
        return Ok(Vec::new());
    }
    let stored = user_operator_scope_repo::list_for_user(state.reader_db(), user.id()).await?;
    // Only registry-recognized identifiers may participate in authorization
    // gates; stray rows (manual SQL, future deprecations) never match.
    let registry = state.permission_registry();
    let mut scopes = Vec::with_capacity(stored.len());
    for scope in stored {
        if registry.contains(&scope) {
            scopes.push(scope);
        } else {
            tracing::warn!(
                user_id = user.id(),
                permission = %scope,
                "dropping unregistered operator scope from stored grants"
            );
        }
    }
    Ok(scopes)
}

/// Validates the username policy: 4-16 characters from ASCII letters,
/// digits, `_`, and `-`.
pub fn validate_username(username: &str) -> Result<()> {
    USERNAME_POLICY.parse(username.trim())?;
    Ok(())
}

/// Validates the email syntax through the shared normalizer (which also
/// lower-cases the domain); does not check availability.
pub fn validate_email(email: &str) -> Result<()> {
    Ok(aster_forge_validation::email::validate_email(email)?)
}

/// A new password the policy refused (AsterForge#756): Forge's floor, 8 to 128 printable ASCII
/// characters (Yggdrasil adds no rule of its own), checked wherever a password is set.
pub fn password_rejected(rejected: &PasswordRejected) -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthPasswordPolicyFailed,
        rejected.to_string(),
    )
}

/// The error of hashing a new password: the policy's refusal, or the hash workers' failure.
pub fn new_password_error(error: NewPasswordError) -> AsterError {
    match error {
        NewPasswordError::Rejected(rejected) => password_rejected(&rejected),
        NewPasswordError::Work(error) => {
            AsterError::internal_error(format!("password hashing: {error}"))
        }
    }
}
