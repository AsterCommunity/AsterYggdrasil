//! The signed-in user's view and the credential input policies shared by the local flows.

use aster_forge_auth::credentials::{NewPasswordError, PasswordRejected};
use aster_forge_auth::flows::ReverifyMethods;
use aster_forge_db::clock::WaitBound;
use chrono::{DateTime, Utc};

use super::session::AuthTokenStatus;
use super::signed_in::SignedInUser;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::user_operator_scope_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{
    DatabaseRuntimeState, PermissionRegistryRuntimeState, RuntimeConfigRuntimeState,
    SharedRuntimeState,
};
use crate::services::user::account::{AccountUser, UserEmailStanding};
use crate::services::user::group::{self, UserQuotaInfo};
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
    /// Who stands behind the address: proven by its owner, assumed (accepted without a mail),
    /// unchecked, or awaiting activation.
    pub email_standing: UserEmailStanding,
    /// Whether a change of the address waits for its confirmation link (the address it goes to
    /// is not shown).
    pub email_change_pending: bool,
    /// Account role (User, Operator, Admin).
    pub role: UserRole,
    /// Operator-only scope grants; empty for non-operator accounts unless
    /// explicitly loaded.
    pub operator_scopes: Vec<PermissionId>,
    /// Account status (active, disabled, pending activation).
    pub status: UserStatus,
    /// Whether the account must change its password before normal use.
    pub must_change_password: bool,
    /// Whether the account has a local password: an account an external provider created starts
    /// without one, and sets its first password without a current one.
    pub has_password: bool,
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
            email_standing: user.email_standing(),
            email_change_pending: user.email_change_pending(),
            role: user.role(),
            operator_scopes,
            status: user.user_status(),
            must_change_password: user.must_change_password(),
            has_password: user.has_password(),
            profile,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
/// How the account can confirm it is you when an operation needs a recent sign-in the session no
/// longer has: the first method to offer at the `/auth/reverify` prompt (`password`, `passkey`
/// or `totp`), `provider_only` when no form can confirm it and the client guides the user back
/// through their linked provider, or `unavailable` when nothing can. A hint: the operation and
/// the confirmation check the method again.
pub enum AuthReverifyMethod {
    /// Confirm in place with the account's local password.
    Password,
    /// Confirm in place with a passkey of the account.
    Passkey,
    /// Confirm in place with a code from the account's active TOTP.
    Totp,
    /// No in-place factor: sign in again through the linked external provider.
    ProviderOnly,
    /// No in-place factor and no linked provider: nothing can confirm the account.
    Unavailable,
}

impl From<ReverifyMethods> for AuthReverifyMethod {
    fn from(method: ReverifyMethods) -> Self {
        match method {
            ReverifyMethods::Password => Self::Password,
            ReverifyMethods::Passkey => Self::Passkey,
            ReverifyMethods::Totp => Self::Totp,
            ReverifyMethods::ProviderOnly => Self::ProviderOnly,
            ReverifyMethods::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// `/auth/me`'s answer: the signed-in user, the session's restriction, and its recent window with
/// the server's time to compare it with.
pub struct CurrentUserInfo {
    /// The signed-in user.
    #[serde(flatten)]
    pub user: AuthUserInfo,
    /// The session's restriction, the same value the sign-in and refresh answers report as
    /// `status`: `authenticated` for a full session, `password_change_required` or
    /// `access_review_required` for a restricted one. The server decides it at the session's
    /// lock; a client reads it here rather than deriving the next step from user fields.
    pub session_status: AuthTokenStatus,
    /// Until when the session counts as recently signed in; `null` once it no longer does. An
    /// operation that needs a recent sign-in (adding a passkey, linking an external account,
    /// asking for a new email address) answers `403 auth.recent_sign_in_required` after it: ask
    /// the user to confirm it's them (`/auth/reverify`) first when it is `null` or about to pass. A
    /// display value: the operation judges the window again.
    pub recent_until: Option<DateTime<Utc>>,
    /// How the account can confirm it is you for such an operation: the method to offer, or
    /// `provider_only`/`unavailable` to guide the user back in instead of showing a prompt.
    pub reverify: AuthReverifyMethod,
    /// The server's time when it answered: compare `recent_until` with it, not with the browser's
    /// clock, which may differ.
    pub now: DateTime<Utc>,
    /// Current group quotas and remaining slots for Minecraft profiles and textures.
    pub quotas: UserQuotaInfo,
}

/// `/auth/me`'s answer for `signed_in`.
///
/// # Errors
///
/// The database and clock errors.
pub async fn current_user_info<S: SharedRuntimeState>(
    state: &S,
    signed_in: &SignedInUser,
) -> Result<CurrentUserInfo> {
    let user = auth_user_info(state, signed_in.user()).await?;
    // A hint read without a lock: what the confirmation prompt offers, or how the client guides
    // the user back in when no form can confirm the account. The operation that asks for a
    // recent sign-in checks the method again under its lock.
    let reverify = state
        .accounts()
        .flows()
        .reverify_methods(signed_in.live().account())
        .await?;
    // Unlocked, after the reads: only shown to the client, which compares `recent_until` with
    // it; nothing here decides on it.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    let quotas = group::account_quotas(
        state,
        signed_in.user().id(),
        signed_in.user().user_group_id(),
    )
    .await?;
    Ok(CurrentUserInfo {
        user,
        session_status: AuthTokenStatus::of(signed_in.live().restriction()),
        recent_until: signed_in.live().recent_until(),
        reverify: reverify.into(),
        now,
        quotas,
    })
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
    USERNAME_POLICY.parse(username.trim()).map_err(|error| {
        AsterError::validation_error_code(AsterErrorCode::AuthUsernameInvalid, error.to_string())
    })?;
    Ok(())
}

/// Validates the email syntax through the shared normalizer (which also
/// lower-cases the domain); does not check availability.
pub fn validate_email(email: &str) -> Result<()> {
    aster_forge_validation::email::validate_email(email).map_err(|error| {
        AsterError::validation_error_code(AsterErrorCode::AuthEmailInvalid, error.to_string())
    })?;
    Ok(())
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
