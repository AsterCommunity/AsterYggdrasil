//! Administrator user management service.

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{
    minecraft_profile_repo, user_operator_scope_repo, user_profile_repo, user_repo,
    yggdrasil_token_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, PermissionRegistryRuntimeState,
    RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::commit_effects::CommitEffects;
use crate::services::user::profile::{self, AvatarAudience, AvatarInfo, UserProfileInfo};
use crate::services::{auth::local, texture, yggdrasil::session_flow};
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_forge_auth::{AccountId, AuthConnection, stage};
use aster_forge_db::transaction::with_effects;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil_model::entities::{user, user_profile};
use aster_yggdrasil_model::types::permission::{PermissionId, PermissionKind, PermissionRegistry};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use rand::RngExt;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

const SUPER_ADMIN_USER_ID: i64 = 1;
const GENERATED_PASSWORD_LENGTH: usize = 24;
const GENERATED_PASSWORD_UPPERCASE: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const GENERATED_PASSWORD_LOWERCASE: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const GENERATED_PASSWORD_DIGITS: &[u8] = b"23456789";
const GENERATED_PASSWORD_SYMBOLS: &[u8] = b"!@#$%^&*-_+=";
const GENERATED_PASSWORD_CHARSET: &[u8] =
    b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_+=";

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Administrator-facing view of a user account with hydrated activity
/// summaries.
pub struct AdminUserInfo {
    /// User identifier.
    pub id: i64,
    /// Account username.
    pub username: String,
    /// Normalized account email.
    pub email: String,
    /// Email awaiting verification before replacing the current one.
    pub pending_email: Option<String>,
    /// Account role (`user`, `operator` or `admin`).
    pub role: UserRole,
    /// Scoped permissions; populated only for operators.
    pub operator_scopes: Vec<PermissionId>,
    /// Account status (`active` or `disabled`).
    pub status: UserStatus,
    /// Whether the next login must set a new password.
    pub must_change_password: bool,
    /// Monotonic counter bumped to invalidate previously issued sessions.
    pub session_version: i64,
    /// Number of Minecraft profiles owned by the user.
    pub profile_count: u64,
    /// Number of currently active auth sessions.
    pub active_session_count: u64,
    /// Display profile summary including the avatar for admin viewing.
    pub profile: UserProfileInfo,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    /// Time the email address was verified, if it has been.
    pub email_verified_at: Option<chrono::DateTime<chrono::Utc>>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Account creation time.
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Account last-update time.
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Result of creating a user; carries the one-time temporary password when
/// the server generated one, omitted from serialization otherwise.
pub struct CreateAdminUserOutput {
    /// The newly created account view.
    pub user: AdminUserInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Plaintext temporary password shown exactly once, only when no
    /// password was supplied in the request.
    pub generated_password: Option<String>,
}

#[derive(Debug, Clone)]
/// Payload for creating a user account from the admin panel.
pub struct AdminCreateUserInput {
    /// Username; trimmed and validated before insert.
    pub username: String,
    /// Email; normalized before insert.
    pub email: String,
    /// Initial password; when blank or omitted a temporary password is
    /// generated and `must_change_password` is forced on.
    pub password: Option<String>,
    /// Requested role; supplying operator scopes downgrades an `admin`
    /// request to an operator with those scopes.
    pub role: UserRole,
    /// Requested operator scopes; ignored (cleared) for plain users.
    pub operator_scopes: Option<Vec<PermissionId>>,
    /// Initial account status.
    pub status: UserStatus,
    /// Force a password change at next login; forced on when the server
    /// generated the password.
    pub must_change_password: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Summary of everything removed alongside a deleted user account.
pub struct DeleteAdminUserOutput {
    /// Snapshot of the account just before deletion.
    pub user: AdminUserInfo,
    /// Number of Minecraft profiles removed.
    pub deleted_profile_count: usize,
    /// Number of profile-bound texture records and blobs removed.
    pub deleted_profile_texture_count: usize,
    /// Number of wardrobe texture records and blobs removed.
    pub deleted_wardrobe_texture_count: usize,
    /// Number of auth sessions revoked.
    pub revoked_session_count: u64,
    /// Number of Yggdrasil access tokens revoked.
    pub revoked_yggdrasil_token_count: u64,
}

#[derive(Debug, Clone)]
/// Payload for partially updating a user account; omitted fields keep their
/// current value. Role, status and operator scopes of the super administrator
/// are immutable.
pub struct AdminUpdateUserInput {
    /// Replacement username.
    pub username: Option<String>,
    /// Replacement email.
    pub email: Option<String>,
    /// Replacement password; changing it invalidates existing sessions.
    pub password: Option<String>,
    /// Replacement role; supplying operator scopes downgrades an `admin`
    /// request to an operator with those scopes.
    pub role: Option<UserRole>,
    /// Replacement operator scopes applied wholesale when provided.
    pub operator_scopes: Option<Vec<PermissionId>>,
    /// Replacement status; disabling the account invalidates its sessions.
    pub status: Option<UserStatus>,
    /// Force a password change at next login.
    pub must_change_password: Option<bool>,
}

#[derive(Debug, Clone)]
/// Optional filters narrowing the admin user listing.
pub struct AdminUserListFilters {
    /// Keyword matched against account identity fields.
    pub keyword: Option<String>,
    /// Restrict the listing to this role.
    pub role: Option<UserRole>,
    /// Restrict the listing to this status.
    pub status: Option<UserStatus>,
}

fn default_user_profile_info() -> UserProfileInfo {
    UserProfileInfo {
        display_name: None,
        avatar: AvatarInfo {
            source: aster_yggdrasil_model::types::user::AvatarSource::None,
            url_512: None,
            url_1024: None,
            version: 0,
        },
    }
}

fn generate_temporary_password() -> String {
    let mut rng = rand::rng();
    let mut bytes = Vec::with_capacity(GENERATED_PASSWORD_LENGTH);
    for charset in [
        GENERATED_PASSWORD_UPPERCASE,
        GENERATED_PASSWORD_LOWERCASE,
        GENERATED_PASSWORD_DIGITS,
        GENERATED_PASSWORD_SYMBOLS,
    ] {
        let index = rng.random_range(0..charset.len());
        bytes.push(charset[index]);
    }
    while bytes.len() < GENERATED_PASSWORD_LENGTH {
        let index = rng.random_range(0..GENERATED_PASSWORD_CHARSET.len());
        bytes.push(GENERATED_PASSWORD_CHARSET[index]);
    }
    for index in (1..bytes.len()).rev() {
        let swap_index = rng.random_range(0..=index);
        bytes.swap(index, swap_index);
    }
    bytes.into_iter().map(char::from).collect()
}

fn normalize_role_and_scopes(
    registry: &PermissionRegistry,
    requested_role: UserRole,
    requested_scopes: Option<Vec<PermissionId>>,
) -> Result<(UserRole, Vec<PermissionId>)> {
    match requested_scopes {
        Some(scopes) => {
            validate_admin_area_permissions(registry, &scopes)?;
            match requested_role {
                UserRole::Admin => Ok((UserRole::Operator, scopes)),
                UserRole::Operator => Ok((UserRole::Operator, scopes)),
                UserRole::User => Ok((UserRole::User, Vec::new())),
            }
        }
        None => match requested_role {
            UserRole::Admin => Ok((UserRole::Admin, Vec::new())),
            UserRole::User => Ok((UserRole::User, Vec::new())),
            UserRole::Operator => Ok((UserRole::Operator, Vec::new())),
        },
    }
}

/// Rejects the grant unless every identifier is registered and names an
/// admin-panel area; player capabilities cannot be granted to staff.
fn validate_admin_area_permissions(
    registry: &PermissionRegistry,
    scopes: &[PermissionId],
) -> Result<()> {
    for scope in scopes {
        let Some(descriptor) = registry.get(scope) else {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::PermissionNotRegistered,
                format!("permission '{scope}' is not registered"),
            ));
        };
        if descriptor.kind != PermissionKind::AdminArea {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::PermissionNotRegistered,
                format!("permission '{scope}' is not an admin-panel permission"),
            ));
        }
    }
    Ok(())
}

fn normalize_update_role_and_scopes(
    registry: &PermissionRegistry,
    existing_role: UserRole,
    requested_role: Option<UserRole>,
    requested_scopes: Option<Vec<PermissionId>>,
    existing_scopes: Vec<PermissionId>,
) -> Result<(UserRole, Option<Vec<PermissionId>>)> {
    if let Some(scopes) = &requested_scopes {
        validate_admin_area_permissions(registry, scopes)?;
    }
    let base_role = requested_role.unwrap_or(existing_role);
    match requested_scopes {
        Some(scopes) => match base_role {
            UserRole::Admin => Ok((UserRole::Operator, Some(scopes))),
            UserRole::Operator => Ok((UserRole::Operator, Some(scopes))),
            UserRole::User => Ok((UserRole::User, Some(Vec::new()))),
        },
        None => match base_role {
            UserRole::Admin => Ok((UserRole::Admin, Some(Vec::new()))),
            UserRole::User => Ok((UserRole::User, Some(Vec::new()))),
            UserRole::Operator => {
                if requested_role == Some(UserRole::Operator) && existing_role != UserRole::Operator
                {
                    Ok((UserRole::Operator, Some(Vec::new())))
                } else if existing_role == UserRole::Operator {
                    Ok((UserRole::Operator, Some(existing_scopes)))
                } else {
                    Ok((UserRole::Operator, Some(Vec::new())))
                }
            }
        },
    }
}

fn validate_identity_input(username: &str, email: &str, password: &str) -> Result<String> {
    local::parse_username(username)?;
    let email = NormalizedEmail::parse(email)?.into_string();
    local::validate_password(password)?;
    Ok(email)
}

/// Returns a cursor-paged listing of accounts with optional keyword, role and
/// status filters; each item is hydrated with profile counts, active session
/// counts, operator scopes and profile summaries.
pub async fn list_users<S>(
    state: &S,
    limit: u64,
    filters: AdminUserListFilters,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> Result<CursorPage<AdminUserInfo, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    tracing::debug!(
        limit,
        has_keyword = filters.keyword.is_some(),
        has_role_filter = filters.role.is_some(),
        has_status_filter = filters.status.is_some(),
        "listing admin users"
    );
    let page = user_repo::list_admin_cursor(
        state.reader_db(),
        user_repo::AdminUserFilters {
            keyword: filters.keyword,
            role: filters.role,
            status: filters.status,
        },
        limit,
        cursor,
    )
    .await?;
    let next_cursor = if page.has_more {
        page.items.last().map(|user| DateTimeIdCursor {
            value: user.created_at,
            id: user.id,
        })
    } else {
        None
    };
    let items = hydrate_users(state, page.items).await?;
    tracing::debug!(
        returned = items.len(),
        total = page.total,
        "listed admin users"
    );
    Ok(CursorPage::new(
        items,
        page.total,
        limit.clamp(1, 100),
        next_cursor,
    ))
}

/// Loads a single account by id with the same hydrated summaries as the
/// listing.
pub async fn get_user<S>(state: &S, id: i64) -> Result<AdminUserInfo>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    tracing::debug!(user_id = id, "loading admin user");
    let user = user_repo::find_by_id(state.reader_db(), id).await?;
    let users = hydrate_users(state, vec![user]).await?;
    users
        .into_iter()
        .next()
        .ok_or_else(|| AsterError::internal_error("admin user hydration returned no item"))
}

/// Guards user-scoped listings: fails with the standard record-not-found
/// error when the account does not exist.
pub async fn ensure_user_exists<S>(state: &S, user_id: i64) -> Result<()>
where
    S: DatabaseRuntimeState,
{
    user_repo::find_by_id(state.reader_db(), user_id)
        .await
        .map(|_| ())
}

/// Creates an account, generating and returning a temporary password when
/// none is supplied (forcing a password change at next login), normalizing
/// the role against the requested operator scopes, and persisting operator
/// scopes transactionally.
pub async fn create_user<S>(state: &S, input: AdminCreateUserInput) -> Result<CreateAdminUserOutput>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let AdminCreateUserInput {
        username,
        email,
        password,
        role,
        operator_scopes,
        status,
        must_change_password,
    } = input;
    tracing::debug!(
        username = %username,
        role = ?role,
        status = ?status,
        "creating admin user"
    );
    let explicit_password = password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let generated_password = explicit_password
        .is_none()
        .then(generate_temporary_password);
    let password = generated_password
        .as_deref()
        .or(explicit_password)
        .ok_or_else(|| AsterError::internal_error("temporary password generation failed"))?;
    let email = validate_identity_input(&username, &email, password)?;
    let password_hash =
        crate::services::auth::local::hash_password_with_runtime(state, password).await?;
    let must_change_password =
        generated_password.is_some() || must_change_password.unwrap_or(false);
    let (role, operator_scopes) =
        normalize_role_and_scopes(state.permission_registry(), role, operator_scopes)?;
    let user = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        let now = crate::runtime::clock::unlocked_write_time(state.clock())?;
        let user = user_repo::create_with_options(
            txn,
            now,
            local::parse_username(&username)?.as_str(),
            &email,
            password_hash.as_str(),
            role,
            status,
            must_change_password,
        )
        .await?;
        if role == UserRole::Operator {
            user_operator_scope_repo::replace_for_user(txn, now, user.id, &operator_scopes).await?;
        }
        // The typed binding anchors the closure's inferred error type
        // (same shape as AsterDrive).
        let created: Result<user::Model> = Ok(user);
        created
    })
    .await?;
    let users = hydrate_users(state, vec![user]).await?;
    tracing::debug!(username, "admin user created");
    let user = users.into_iter().next().ok_or_else(|| {
        AsterError::internal_error("created admin user hydration returned no item")
    })?;
    Ok(CreateAdminUserOutput {
        user,
        generated_password,
    })
}

/// Applies a partial update to an account after rejecting protected changes
/// to the super administrator; password changes, disabling and forced password
/// resets bump the session version so previously issued sessions stop
/// refreshing.
pub async fn update_user<S>(
    state: &S,
    id: i64,
    input: AdminUpdateUserInput,
) -> Result<AdminUserInfo>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let AdminUpdateUserInput {
        username,
        email,
        password,
        role,
        operator_scopes,
        status,
        must_change_password,
    } = input;
    tracing::debug!(
        user_id = id,
        username_changed = username.is_some(),
        email_changed = email.is_some(),
        password_changed = password.is_some(),
        role_changed = role.is_some(),
        status_changed = status.is_some(),
        must_change_password_changed = must_change_password.is_some(),
        "updating admin user"
    );
    let normalized_username = username
        .map(|value| Ok::<_, AsterError>(local::parse_username(&value)?.as_str().to_owned()))
        .transpose()?;
    let normalized_email = email
        .map(|value| NormalizedEmail::parse(&value).map(NormalizedEmail::into_string))
        .transpose()?;
    let password_hash = match password {
        Some(password) => {
            local::validate_password(&password)?;
            Some(
                crate::services::auth::local::hash_password_with_runtime(state, &password)
                    .await?
                    .into_string(),
            )
        }
        None => None,
    };
    let bump_session_version = password_hash.is_some()
        || status == Some(UserStatus::Disabled)
        || must_change_password.is_some();
    let user = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // The decision reads (current role/scopes) run on a **locked** user
        // row inside the transaction: two concurrent admin writes to the
        // same account serialize on the row instead of stacking lost
        // updates — a plain read under READ COMMITTED would still let the
        // second writer overwrite the first. The expensive Argon2 hashing
        // stays outside the transaction.
        let existing = user_repo::lock_by_id(txn, id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("admin user #{id}")))?;
        // Read after the account lock: the time dates this update.
        let now = state.clock().now(&existing)?;
        if id == SUPER_ADMIN_USER_ID
            && (role.is_some() || status.is_some() || operator_scopes.is_some())
        {
            let role_changed = role.is_some_and(|next| next != existing.role);
            let status_changed = status.is_some_and(|next| next != existing.status);
            if role_changed || status_changed || operator_scopes.is_some() {
                return Err(AsterError::auth_forbidden(
                    "super administrator role, status, and permissions cannot be changed",
                ));
            }
        }
        let existing_scopes = user_operator_scope_repo::list_for_user(txn, id).await?;
        let (normalized_role, normalized_operator_scopes) = normalize_update_role_and_scopes(
            state.permission_registry(),
            existing.role,
            role,
            operator_scopes,
            existing_scopes,
        )?;
        let user = user_repo::update_admin(
            txn,
            now,
            id,
            user_repo::AdminUpdateUserInput {
                username: normalized_username,
                email: normalized_email,
                password_hash,
                role: Some(normalized_role),
                status,
                must_change_password,
                bump_session_version,
            },
        )
        .await?;
        if let Some(scopes) = normalized_operator_scopes.as_deref() {
            user_operator_scope_repo::replace_for_user(txn, now, id, scopes).await?;
        }
        Ok(user)
    })
    .await?;
    let users = hydrate_users(state, vec![user]).await?;
    tracing::debug!(user_id = id, "admin user updated");
    users
        .into_iter()
        .next()
        .ok_or_else(|| AsterError::internal_error("updated admin user hydration returned no item"))
}

/// Revokes every active auth session for the account and bumps its session
/// version, returning the number of sessions removed.
pub async fn revoke_user_sessions<S>(state: &S, user_id: i64) -> Result<u64>
where
    S: DatabaseRuntimeState,
{
    tracing::debug!(user_id, "revoking admin user sessions");
    user_repo::find_by_id(state.reader_db(), user_id).await?;
    // The version bump and the revocation commit together: a partial
    // failure must not leave sessions listing as active while every
    // refresh is already rejected by the bumped version.
    let removed = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Dates the revocation; no stored time decides which sessions it ends.
        let now = crate::runtime::clock::unlocked_write_time(state.clock())?;
        user_repo::bump_session_version(txn, now, user_id).await?;
        user_repo::revoke_sessions_for_user(txn, now, user_id).await
    })
    .await?;
    tracing::debug!(user_id, removed, "admin user sessions revoked");
    Ok(removed)
}

/// Deletes an account together with all dependent state: Minecraft profiles
/// and their textures, every asset the account owns, auth sessions,
/// Yggdrasil tokens, and the account's verification links and cooldowns. All
/// database changes commit in **one** transaction: a
/// failure that rolled back leaves the account intact. When the commit
/// outcome is unknown the error is returned although the account may already
/// be deleted; caches are invalidated in that case too. Stored objects are
/// released only after a confirmed commit: unreferenced texture blobs are
/// reclaimed later by the orphan sweep, but uploaded avatar objects are not
/// (the sweep only covers texture keys) and need manual cleanup after an
/// unknown outcome. The super administrator cannot be deleted.
pub async fn delete_user<S>(state: &S, user_id: i64) -> Result<DeleteAdminUserOutput>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState,
{
    if user_id == SUPER_ADMIN_USER_ID {
        return Err(AsterError::auth_forbidden(
            "super administrator cannot be deleted",
        ));
    }

    tracing::debug!(user_id, "deleting admin user");
    let user = get_user(state, user_id).await?;
    let teardown = with_effects(
        &AuthConnection::new(state.writer_db()),
        CommitEffects::new(state),
        async |auth, effects| -> Result<_> {
            let txn = &auth.transaction();
            let user = user_repo::lock_by_id(txn, user_id)
                .await?
                .ok_or_else(|| AsterError::record_not_found(format!("user #{user_id}")))?;
            // Read after the account lock: the time dates the revocations below.
            let now = state.clock().now(&user)?;
            let avatar_profile = user_profile_repo::find_by_user_id(txn, user_id).await?;
            let mut deleted_profile_count = 0usize;
            let mut deleted_profile_texture_count = 0usize;
            let mut revoked_yggdrasil_token_count = 0u64;
            for profile in minecraft_profile_repo::list_by_user(txn, user_id).await? {
                let deleted =
                    session_flow::delete_profile_on(txn, state.clock(), effects, &profile).await?;
                deleted_profile_count += 1;
                deleted_profile_texture_count += deleted.deleted_texture_count;
                revoked_yggdrasil_token_count += deleted.revoked_token_count;
            }
            let deleted_assets =
                texture::delete_all_assets_for_user_on(txn, state.clock(), effects, user_id)
                    .await?;
            let revoked_session_count =
                user_repo::revoke_sessions_for_user(txn, now, user_id).await?;
            let (revoked_token_rows, token_hashes) =
                yggdrasil_token_repo::revoke_all_for_user_returning_hashes(txn, now, user_id)
                    .await?;
            effects.invalidate_tokens(token_hashes);
            // A later account with the same id (after `database-migrate`) must not inherit the
            // account's links or cooldowns.
            let stores = state.forge_stores();
            let cooldown = auth
                .account_locked(AccountId::new(user_id))
                .advance::<stage::Cooldown>();
            stores
                .verification_cooldowns
                .delete_account_in(&cooldown)
                .await?;
            stores
                .verification_tokens
                .delete_account_in(&cooldown.advance::<stage::Token>())
                .await?;
            user_repo::delete_by_id(txn, user_id).await?;
            Ok(DeletedUserTeardown {
                avatar_profile,
                deleted_profile_count,
                deleted_profile_texture_count,
                deleted_wardrobe_texture_count: deleted_assets.wardrobe,
                revoked_session_count,
                revoked_yggdrasil_token_count: revoked_yggdrasil_token_count + revoked_token_rows,
            })
        },
    )
    .await?;
    if let Some(avatar_profile) = teardown.avatar_profile.as_ref() {
        profile::delete_upload_objects(state, avatar_profile).await;
    }

    tracing::debug!(
        user_id,
        deleted_profile_count = teardown.deleted_profile_count,
        deleted_profile_texture_count = teardown.deleted_profile_texture_count,
        deleted_wardrobe_texture_count = teardown.deleted_wardrobe_texture_count,
        revoked_session_count = teardown.revoked_session_count,
        revoked_yggdrasil_token_count = teardown.revoked_yggdrasil_token_count,
        "admin user deleted"
    );
    Ok(DeleteAdminUserOutput {
        user,
        deleted_profile_count: teardown.deleted_profile_count,
        deleted_profile_texture_count: teardown.deleted_profile_texture_count,
        deleted_wardrobe_texture_count: teardown.deleted_wardrobe_texture_count,
        revoked_session_count: teardown.revoked_session_count,
        revoked_yggdrasil_token_count: teardown.revoked_yggdrasil_token_count,
    })
}

struct DeletedUserTeardown {
    avatar_profile: Option<user_profile::Model>,
    deleted_profile_count: usize,
    deleted_profile_texture_count: usize,
    deleted_wardrobe_texture_count: usize,
    revoked_session_count: u64,
    revoked_yggdrasil_token_count: u64,
}

async fn hydrate_users<S>(state: &S, users: Vec<user::Model>) -> Result<Vec<AdminUserInfo>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let ids = users.iter().map(|user| user.id).collect::<Vec<_>>();
    tracing::debug!(count = ids.len(), "hydrating admin user summaries");
    let profile_counts = user_repo::count_profiles_by_user_ids(state.reader_db(), &ids).await?;
    let active_session_counts = user_repo::count_active_sessions_by_user_ids(
        state.reader_db(),
        crate::runtime::clock::read_time(state.clock())?,
        &ids,
    )
    .await?;
    // Read from the same handle as the role on the user rows. The reader
    // observes every committed write (it is the writer pool, or a read-only
    // pool on the same SQLite file), so create/update responses still see
    // the scopes they just stored.
    let operator_scope_map =
        user_operator_scope_repo::list_for_user_ids(state.reader_db(), &ids).await?;
    let profile_infos =
        profile::get_profile_info_map(state, &users, AvatarAudience::AdminUser).await?;
    Ok(users
        .into_iter()
        .map(|user| AdminUserInfo {
            id: user.id,
            username: user.username,
            email: user.email,
            pending_email: user.pending_email,
            role: user.role,
            operator_scopes: if user.role == UserRole::Operator {
                operator_scope_map
                    .get(&user.id)
                    .cloned()
                    .unwrap_or_default()
            } else {
                Vec::new()
            },
            status: user.status,
            must_change_password: user.must_change_password,
            session_version: user.session_version,
            profile_count: profile_counts.get(&user.id).copied().unwrap_or(0),
            active_session_count: active_session_counts.get(&user.id).copied().unwrap_or(0),
            profile: profile_infos
                .get(&user.id)
                .cloned()
                .unwrap_or_else(default_user_profile_info),
            email_verified_at: user.email_verified_at,
            created_at: user.created_at,
            updated_at: user.updated_at,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use crate::runtime::test_support::wall_now;
    use aster_forge_db::ExecuteSql;
    use std::sync::Arc;

    use crate::db::repository::wardrobe_item_repo;
    use chrono::Duration;
    use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, Set};

    use super::*;
    use crate::db::repository::{
        auth_session_repo, minecraft_profile_texture_repo, minecraft_texture_repo,
        user_profile_repo,
    };
    use crate::runtime::AppState;
    use aster_yggdrasil_model::entities::{
        auth_session, minecraft_profile, minecraft_texture, user_profile,
    };
    use aster_yggdrasil_model::types::permission::permission;
    use aster_yggdrasil_model::types::{
        user::AvatarSource, yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
        yggdrasil::MinecraftTextureVisibility,
    };
    struct TestContext {
        state: AppState,
        texture_root: std::path::PathBuf,
    }

    async fn test_context() -> TestContext {
        let suffix = uuid::Uuid::new_v4();
        let root = std::env::temp_dir().join(format!("asteryggdrasil-admin-users-{suffix}"));
        let texture_root = root.join("storage");
        let test_db = crate::runtime::test_support::memory_database().await;
        crate::services::ops::config::ensure_defaults(&test_db.stores.system_config)
            .await
            .expect("admin user test defaults should seed");
        let config = Arc::new(crate::config::Config {
            texture_storage: aster_yggdrasil_texture_storage::TextureStorageConfig {
                backend: "local".to_string(),
                local_root: texture_root.to_string_lossy().to_string(),
                ..Default::default()
            },
            ..Default::default()
        });
        let state = crate::runtime::test_support::setup_state_with_config(test_db, config).await;
        TestContext {
            state,
            texture_root,
        }
    }

    async fn insert_user(state: &AppState, username: &str) -> user::Model {
        user_repo::create(
            state.writer_db(),
            wall_now(),
            username,
            &format!("{username}@example.com"),
            "password-hash",
            UserRole::User,
        )
        .await
        .expect("admin user test user should insert")
    }

    async fn insert_profile(
        state: &AppState,
        user_id: i64,
        name: &str,
    ) -> minecraft_profile::Model {
        minecraft_profile_repo::create(
            state.writer_db(),
            wall_now(),
            user_id,
            &aster_forge_utils::id::new_short_token(),
            name,
            MinecraftTextureModel::Default,
            "skin,cape",
        )
        .await
        .expect("admin user test profile should insert")
    }

    async fn insert_texture(
        state: &AppState,
        user_id: i64,
        storage_key: &str,
        enters_wardrobe: bool,
    ) -> minecraft_texture_repo::TextureAsset {
        let source = std::env::temp_dir().join(format!(
            "asteryggdrasil-texture-{}.png",
            uuid::Uuid::new_v4()
        ));
        tokio::fs::write(&source, [1, 2, 3, 4])
            .await
            .expect("admin user test source texture should write");
        state
            .texture_storage()
            .put_file(storage_key, &source)
            .await
            .expect("admin user test texture blob should store");
        let _ = tokio::fs::remove_file(&source).await;

        let blob = crate::db::repository::texture_blob_repo::create(
            state.writer_db(),
            wall_now(),
            crate::db::repository::texture_blob_repo::CreateTextureBlob {
                hash: storage_key,
                storage_key,
                mime_type: "image/png",
                file_size: 4,
            },
        )
        .await
        .expect("fixture blob should insert");
        let texture =
            aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
                minecraft_texture_repo::create(
                    txn,
                    wall_now(),
                    minecraft_texture_repo::CreateMinecraftTexture {
                        blob_id: blob.id,
                        user_id,
                        texture_type: MinecraftTextureType::Skin,
                        width: 64,
                        height: 64,
                        texture_model: MinecraftTextureModel::Default,
                        visibility: MinecraftTextureVisibility::Private,
                    },
                )
                .await
            })
            .await
            .expect("admin user test texture should insert");
        if enters_wardrobe {
            wardrobe_item_repo::create(state.writer_db(), wall_now(), &texture, None)
                .await
                .expect("admin user test wardrobe entry should insert");
        }
        texture
    }

    async fn insert_active_session(state: &AppState, user_id: i64, id: &str) {
        let now = wall_now();
        auth_session_repo::create(
            state.writer_db(),
            auth_session::ActiveModel {
                id: Set(id.to_string()),
                user_id: Set(user_id),
                current_refresh_jti: Set(format!("{id}-jti")),
                previous_refresh_jti: Set(None),
                refresh_expires_at: Set(now + Duration::hours(1)),
                user_agent: Set(None),
                ip_address: Set(None),
                created_at: Set(now),
                last_seen_at: Set(now),
                revoked_at: Set(None),
            },
        )
        .await
        .expect("admin user test session should insert");
    }

    async fn insert_yggdrasil_token(
        state: &AppState,
        user_id: i64,
        access_hash: &str,
        selected_profile_id: Option<i64>,
    ) {
        let now = wall_now();
        yggdrasil_token_repo::create(
            state.writer_db(),
            yggdrasil_token_repo::CreateYggdrasilToken {
                user_id,
                access_token_hash: access_hash,
                client_token: access_hash,
                selected_profile_id,
                issued_at: now,
                expires_at: now + Duration::hours(1),
                user_agent: None,
                ip_address: None,
            },
        )
        .await
        .expect("admin user test yggdrasil token should insert");
    }

    async fn create_uploaded_avatar(ctx: &TestContext, user_id: i64) -> String {
        let now = wall_now();
        let avatar_prefix = format!("avatar/user/{user_id}/v1");
        user_profile_repo::create(
            ctx.state.writer_db(),
            user_profile::ActiveModel {
                user_id: Set(user_id),
                display_name: Set(Some("Display Cat".to_string())),
                avatar_source: Set(AvatarSource::Upload),
                avatar_key: Set(Some(avatar_prefix.clone())),
                avatar_version: Set(1),
                created_at: Set(now),
                updated_at: Set(now),
            },
        )
        .await
        .expect("admin user test user profile should insert");
        let source = std::env::temp_dir().join(format!(
            "asteryggdrasil-avatar-{}.webp",
            uuid::Uuid::new_v4()
        ));
        tokio::fs::write(&source, b"avatar")
            .await
            .expect("admin user test avatar source should write");
        for size in [512, 1024] {
            ctx.state
                .texture_storage()
                .put_file(&format!("{avatar_prefix}/{size}.webp"), &source)
                .await
                .expect("admin user test avatar object should store");
        }
        let _ = tokio::fs::remove_file(&source).await;
        avatar_prefix
    }

    async fn count_users(state: &AppState) -> u64 {
        user::Entity::find()
            .count(state.reader_db())
            .await
            .expect("admin user test user count should load")
    }

    fn create_input(
        username: &str,
        email: &str,
        password: Option<&str>,
        role: UserRole,
        operator_scopes: Option<Vec<PermissionId>>,
        status: UserStatus,
        must_change_password: Option<bool>,
    ) -> AdminCreateUserInput {
        AdminCreateUserInput {
            username: username.to_string(),
            email: email.to_string(),
            password: password.map(str::to_string),
            role,
            operator_scopes,
            status,
            must_change_password,
        }
    }

    #[tokio::test]
    async fn create_list_get_and_update_user_cover_admin_workflow() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let created = create_user(
            &ctx.state,
            create_input(
                " new-user ",
                " NEW-USER@EXAMPLE.COM ",
                None,
                UserRole::User,
                None,
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap();

        assert_eq!(created.user.username, "new-user");
        assert_eq!(created.user.email, "new-user@example.com");
        assert!(created.generated_password.is_some());
        assert!(created.user.must_change_password);

        let page = list_users(
            &ctx.state,
            20,
            AdminUserListFilters {
                keyword: Some("NEW-USER".to_string()),
                role: Some(UserRole::User),
                status: Some(UserStatus::Active),
            },
            None,
        )
        .await
        .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].username, "new-user");

        let updated = update_user(
            &ctx.state,
            created.user.id,
            AdminUpdateUserInput {
                username: Some("renamed-user".to_string()),
                email: Some("renamed@example.com".to_string()),
                password: Some("new-password".to_string()),
                role: Some(UserRole::Admin),
                operator_scopes: None,
                status: Some(UserStatus::Disabled),
                must_change_password: Some(true),
            },
        )
        .await
        .unwrap();

        assert_eq!(updated.username, "renamed-user");
        assert_eq!(updated.email, "renamed@example.com");
        assert_eq!(updated.role, UserRole::Admin);
        assert_eq!(updated.status, UserStatus::Disabled);
        assert!(updated.must_change_password);

        let loaded = get_user(&ctx.state, created.user.id).await.unwrap();
        assert_eq!(loaded.username, "renamed-user");
    }

    #[tokio::test]
    async fn update_user_rejects_super_admin_role_or_status_changes() {
        let ctx = test_context().await;
        let super_admin = insert_user(&ctx.state, "root-user").await;
        assert_eq!(super_admin.id, SUPER_ADMIN_USER_ID);

        let error = update_user(
            &ctx.state,
            super_admin.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: Some(UserRole::Admin),
                operator_scopes: None,
                status: Some(UserStatus::Disabled),
                must_change_password: None,
            },
        )
        .await
        .unwrap_err();

        assert!(error.message().contains("super administrator"));
    }

    #[tokio::test]
    async fn create_user_normalizes_operator_scopes_by_role() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;

        let operator = create_user(
            &ctx.state,
            create_input(
                "operator-user",
                "operator@example.com",
                Some("operator-password"),
                UserRole::Operator,
                Some(vec![
                    permission::admin::USERS,
                    permission::admin::TEXTURE_LIBRARY,
                    permission::admin::USERS,
                ]),
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap();

        assert_eq!(operator.user.role, UserRole::Operator);
        assert_eq!(
            operator.user.operator_scopes,
            vec![permission::admin::TEXTURE_LIBRARY, permission::admin::USERS]
        );

        let admin_with_scopes = create_user(
            &ctx.state,
            create_input(
                "scoped-admin",
                "scoped-admin@example.com",
                Some("scoped-admin-password"),
                UserRole::Admin,
                Some(vec![permission::admin::AUDIT]),
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap();

        assert_eq!(admin_with_scopes.user.role, UserRole::Operator);
        assert_eq!(
            admin_with_scopes.user.operator_scopes,
            vec![permission::admin::AUDIT]
        );

        let user_with_scopes = create_user(
            &ctx.state,
            create_input(
                "scoped-user",
                "scoped-user@example.com",
                Some("scoped-user-password"),
                UserRole::User,
                Some(vec![permission::admin::TASKS]),
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap();

        assert_eq!(user_with_scopes.user.role, UserRole::User);
        assert!(user_with_scopes.user.operator_scopes.is_empty());
        assert!(
            user_operator_scope_repo::list_for_user(
                ctx.state.reader_db(),
                user_with_scopes.user.id
            )
            .await
            .unwrap()
            .is_empty()
        );
    }

    #[tokio::test]
    async fn update_user_normalizes_scope_changes_and_preserves_operator_scopes() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let target = create_user(
            &ctx.state,
            create_input(
                "target-user",
                "target@example.com",
                Some("target-password"),
                UserRole::Admin,
                None,
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap()
        .user;

        let downgraded = update_user(
            &ctx.state,
            target.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: None,
                operator_scopes: Some(vec![permission::admin::TEXTURE_LIBRARY]),
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(downgraded.role, UserRole::Operator);
        assert_eq!(
            downgraded.operator_scopes,
            vec![permission::admin::TEXTURE_LIBRARY]
        );

        let promoted = update_user(
            &ctx.state,
            target.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: Some(UserRole::Admin),
                operator_scopes: None,
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(promoted.role, UserRole::Admin);
        assert!(promoted.operator_scopes.is_empty());
        assert!(
            user_operator_scope_repo::list_for_user(ctx.state.reader_db(), target.id)
                .await
                .unwrap()
                .is_empty()
        );

        let downgraded_again = update_user(
            &ctx.state,
            target.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: Some(UserRole::Admin),
                operator_scopes: Some(vec![permission::admin::AUDIT]),
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(downgraded_again.role, UserRole::Operator);
        assert_eq!(
            downgraded_again.operator_scopes,
            vec![permission::admin::AUDIT]
        );

        let renamed_operator = update_user(
            &ctx.state,
            target.id,
            AdminUpdateUserInput {
                username: Some("renamed-operator".to_string()),
                email: None,
                password: None,
                role: None,
                operator_scopes: None,
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(renamed_operator.role, UserRole::Operator);
        assert_eq!(
            renamed_operator.operator_scopes,
            vec![permission::admin::AUDIT]
        );

        let demoted_user = update_user(
            &ctx.state,
            target.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: Some(UserRole::User),
                operator_scopes: Some(vec![permission::admin::TASKS]),
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();

        assert_eq!(demoted_user.role, UserRole::User);
        assert!(demoted_user.operator_scopes.is_empty());
        assert!(
            user_operator_scope_repo::list_for_user(ctx.state.reader_db(), target.id)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn update_user_rejects_super_admin_scope_changes_even_when_role_is_unchanged() {
        let ctx = test_context().await;
        let super_admin = insert_user(&ctx.state, "root-user").await;
        assert_eq!(super_admin.id, SUPER_ADMIN_USER_ID);

        let error = update_user(
            &ctx.state,
            super_admin.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: None,
                operator_scopes: Some(Vec::new()),
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap_err();

        assert!(error.message().contains("super administrator"));
    }

    #[tokio::test]
    async fn auth_user_info_includes_operator_scopes_only_for_operator() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let operator = create_user(
            &ctx.state,
            create_input(
                "auth-operator",
                "auth-operator@example.com",
                Some("auth-operator-password"),
                UserRole::Operator,
                Some(vec![permission::admin::TEXTURE_LIBRARY]),
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap()
        .user;
        let user = create_user(
            &ctx.state,
            create_input(
                "auth-user",
                "auth-user@example.com",
                Some("auth-user-password"),
                UserRole::User,
                Some(vec![permission::admin::USERS]),
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap()
        .user;

        let operator_model = user_repo::find_by_id(ctx.state.reader_db(), operator.id)
            .await
            .unwrap();
        let operator_info =
            local::auth_user_info(&ctx.state, ctx.state.reader_db(), operator_model)
                .await
                .unwrap();
        assert_eq!(
            operator_info.operator_scopes,
            vec![permission::admin::TEXTURE_LIBRARY]
        );

        let user_model = user_repo::find_by_id(ctx.state.reader_db(), user.id)
            .await
            .unwrap();
        let user_info = local::auth_user_info(&ctx.state, ctx.state.reader_db(), user_model)
            .await
            .unwrap();
        assert!(user_info.operator_scopes.is_empty());
    }

    #[tokio::test]
    async fn revoke_user_sessions_revokes_sessions_and_bumps_session_version() {
        let ctx = test_context().await;
        let user = insert_user(&ctx.state, "session-target").await;
        insert_active_session(&ctx.state, user.id, "session-a").await;
        insert_active_session(&ctx.state, user.id, "session-b").await;

        let removed = revoke_user_sessions(&ctx.state, user.id).await.unwrap();

        assert_eq!(removed, 2);
        let updated = user_repo::find_by_id(ctx.state.reader_db(), user.id)
            .await
            .unwrap();
        assert_eq!(updated.session_version, user.session_version + 1);
        let active_count = user_repo::count_active_sessions_by_user_ids(
            ctx.state.reader_db(),
            wall_now(),
            &[user.id],
        )
        .await
        .unwrap();
        assert_eq!(active_count.get(&user.id).copied().unwrap_or(0), 0);
    }

    #[tokio::test]
    async fn delete_user_cleans_profiles_textures_avatar_sessions_and_tokens() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let user = insert_user(&ctx.state, "delete-target").await;
        let avatar_prefix = create_uploaded_avatar(&ctx, user.id).await;
        let profile = insert_profile(&ctx.state, user.id, "DeleteTarget").await;
        let profile_texture =
            insert_texture(&ctx.state, user.id, "profile/delete-target-skin.png", false).await;
        minecraft_profile_texture_repo::upsert_for_profile(
            ctx.state.writer_db(),
            wall_now(),
            minecraft_profile_texture_repo::UpsertMinecraftProfileTexture {
                profile_id: profile.id,
                texture_id: profile_texture.id,
                texture_type: MinecraftTextureType::Skin,
            },
        )
        .await
        .unwrap();
        let wardrobe_texture =
            insert_texture(&ctx.state, user.id, "wardrobe/delete-target-skin.png", true).await;
        insert_active_session(&ctx.state, user.id, "delete-session").await;
        insert_yggdrasil_token(
            &ctx.state,
            user.id,
            "selected-profile-token",
            Some(profile.id),
        )
        .await;
        insert_yggdrasil_token(&ctx.state, user.id, "user-token", None).await;

        let output = match delete_user(&ctx.state, user.id).await {
            Ok(output) => output,
            Err(error) => {
                eprintln!("DELETE_USER_ERR: {error:?}");
                panic!("delete_user failed: {error:?}");
            }
        };

        assert_eq!(output.user.id, user.id);
        assert_eq!(
            output.user.profile.display_name,
            Some("Display Cat".to_string())
        );
        assert_eq!(output.deleted_profile_count, 1);
        assert_eq!(output.deleted_profile_texture_count, 1);
        assert_eq!(output.deleted_wardrobe_texture_count, 1);
        assert_eq!(output.revoked_session_count, 1);
        assert_eq!(output.revoked_yggdrasil_token_count, 2);
        assert!(
            user_repo::find_by_id(ctx.state.reader_db(), user.id)
                .await
                .is_err()
        );
        assert!(
            minecraft_profile::Entity::find()
                .filter(minecraft_profile::Column::UserId.eq(user.id))
                .count(ctx.state.reader_db())
                .await
                .unwrap()
                == 0
        );
        assert!(
            minecraft_texture::Entity::find()
                .filter(minecraft_texture::Column::UserId.eq(user.id))
                .count(ctx.state.reader_db())
                .await
                .unwrap()
                == 0
        );
        assert!(
            !ctx.state
                .texture_storage()
                .exists(&format!("{avatar_prefix}/512.webp"))
                .await
                .unwrap()
        );
        assert!(
            !ctx.state
                .texture_storage()
                .exists(&format!("{avatar_prefix}/1024.webp"))
                .await
                .unwrap()
        );
        assert!(
            !ctx.state
                .texture_storage()
                .exists(&profile_texture.storage_key)
                .await
                .unwrap()
        );
        assert!(
            !ctx.state
                .texture_storage()
                .exists(&wardrobe_texture.storage_key)
                .await
                .unwrap()
        );
        assert_eq!(count_users(&ctx.state).await, 1);

        let _ = tokio::fs::remove_dir_all(&ctx.texture_root).await;
    }

    #[tokio::test]
    async fn delete_user_releases_blobs_of_unbound_historical_assets() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let user = insert_user(&ctx.state, "history-target").await;
        // A retained historical asset: neither collected nor equipped. The
        // users FK cascade used to delete it without releasing its blob.
        let historical =
            insert_texture(&ctx.state, user.id, "history/unbound-skin.png", false).await;

        let output = delete_user(&ctx.state, user.id).await.unwrap();

        assert_eq!(output.deleted_wardrobe_texture_count, 0);
        assert!(
            crate::db::repository::texture_blob_repo::find_by_id(
                ctx.state.writer_db(),
                historical.blob_id
            )
            .await
            .unwrap()
            .is_none()
        );
        assert!(
            !ctx.state
                .texture_storage()
                .exists(&historical.storage_key)
                .await
                .unwrap()
        );
        let _ = tokio::fs::remove_dir_all(&ctx.texture_root).await;
    }

    #[tokio::test]
    async fn delete_user_failure_keeps_the_whole_account() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let user = insert_user(&ctx.state, "atomic-target").await;
        let avatar_prefix = create_uploaded_avatar(&ctx, user.id).await;
        let profile = insert_profile(&ctx.state, user.id, "AtomicTarget").await;
        let wardrobe_texture =
            insert_texture(&ctx.state, user.id, "wardrobe/atomic-skin.png", true).await;
        insert_active_session(&ctx.state, user.id, "atomic-session").await;
        insert_yggdrasil_token(&ctx.state, user.id, "atomic-token", Some(profile.id)).await;
        // Fail the very last statement of the teardown.
        ctx.state
            .writer_db()
            .execute_sql(
                "CREATE TRIGGER fail_user_delete BEFORE DELETE ON users \
                 BEGIN SELECT RAISE(ABORT, 'injected user delete failure'); END",
            )
            .await
            .unwrap();

        let error = delete_user(&ctx.state, user.id).await.unwrap_err();
        // The failure must come from the injected last statement, not from an
        // earlier step that would leave everything in place anyway.
        assert!(
            error.to_string().contains("injected user delete failure"),
            "unexpected failure: {error}"
        );

        assert!(
            minecraft_profile_repo::find_by_id(ctx.state.writer_db(), profile.id)
                .await
                .is_ok()
        );
        assert!(
            minecraft_texture_repo::find_by_id(ctx.state.writer_db(), wardrobe_texture.id)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            ctx.state
                .texture_storage()
                .exists(&wardrobe_texture.storage_key)
                .await
                .unwrap()
        );
        assert!(
            ctx.state
                .texture_storage()
                .exists(&format!("{avatar_prefix}/512.webp"))
                .await
                .unwrap()
        );
        let active_sessions = user_repo::count_active_sessions_by_user_ids(
            ctx.state.writer_db(),
            wall_now(),
            &[user.id],
        )
        .await
        .unwrap();
        assert_eq!(active_sessions.get(&user.id).copied(), Some(1));
        assert_eq!(
            yggdrasil_token_repo::list_active_hashes_for_user(ctx.state.writer_db(), user.id)
                .await
                .unwrap()
                .len(),
            1
        );
        let _ = tokio::fs::remove_dir_all(&ctx.texture_root).await;
    }

    #[tokio::test]
    async fn delete_user_allows_user_without_related_records() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;
        let user = insert_user(&ctx.state, "plain-target").await;

        let output = match delete_user(&ctx.state, user.id).await {
            Ok(output) => output,
            Err(error) => {
                eprintln!("DELETE_USER_ERR: {error:?}");
                panic!("delete_user failed: {error:?}");
            }
        };

        assert_eq!(output.deleted_profile_count, 0);
        assert_eq!(output.deleted_profile_texture_count, 0);
        assert_eq!(output.deleted_wardrobe_texture_count, 0);
        assert_eq!(output.revoked_session_count, 0);
        assert_eq!(output.revoked_yggdrasil_token_count, 0);
        assert!(
            user_repo::find_by_id(ctx.state.reader_db(), user.id)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn delete_user_rejects_super_admin_and_missing_user() {
        let ctx = test_context().await;
        let super_admin = insert_user(&ctx.state, "root-user").await;
        assert_eq!(super_admin.id, SUPER_ADMIN_USER_ID);

        let super_error = delete_user(&ctx.state, super_admin.id).await.unwrap_err();
        assert!(super_error.message().contains("super administrator"));
        assert!(
            user_repo::find_by_id(ctx.state.reader_db(), super_admin.id)
                .await
                .is_ok()
        );

        let missing_error = delete_user(&ctx.state, 404).await.unwrap_err();
        assert!(missing_error.message().contains("user #404"));
    }

    #[tokio::test]
    async fn operator_scope_normalization_covers_transition_arms() {
        let ctx = test_context().await;
        let _super_admin = insert_user(&ctx.state, "root-user").await;

        // Operator created without scopes: the (Operator, None) creation arm.
        let bare = create_user(
            &ctx.state,
            create_input(
                "bare-operator",
                "bare-operator@example.com",
                Some("bare-operator-password"),
                UserRole::Operator,
                None,
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap();
        assert!(bare.user.operator_scopes.is_empty());

        // Update with a replacement set: (Operator, Some(scopes)).
        let with_scopes = update_user(
            &ctx.state,
            bare.user.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: None,
                operator_scopes: Some(vec![permission::admin::AUDIT]),
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(with_scopes.operator_scopes, vec![permission::admin::AUDIT]);

        // Promoting a plain user to operator without scopes grants an empty
        // set: requested Some(Operator), existing non-operator.
        let plain = create_user(
            &ctx.state,
            create_input(
                "promoted-user",
                "promoted-user@example.com",
                Some("promoted-user-password"),
                UserRole::User,
                None,
                UserStatus::Active,
                None,
            ),
        )
        .await
        .unwrap();
        let promoted = update_user(
            &ctx.state,
            plain.user.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: Some(UserRole::Operator),
                operator_scopes: None,
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(promoted.role, UserRole::Operator);
        assert!(promoted.operator_scopes.is_empty());

        // Requesting operator again on an existing operator without scopes
        // keeps the stored grant set.
        let kept = update_user(
            &ctx.state,
            bare.user.id,
            AdminUpdateUserInput {
                username: None,
                email: None,
                password: None,
                role: Some(UserRole::Operator),
                operator_scopes: None,
                status: None,
                must_change_password: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(kept.operator_scopes, vec![permission::admin::AUDIT]);
    }
}
