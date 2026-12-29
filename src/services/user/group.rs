//! User group quotas: group CRUD for administrators and the per-user limits enforced on
//! profile creation and texture upload.
//!
//! Membership is one group per account: `account_profiles.user_group_id` names it, and `NULL`
//! means the default group. Every quota is a count with `0` meaning unlimited. Enforcement runs
//! inside the caller's write transaction after the owner's profile row is locked, so concurrent
//! creations serialize on that row and cannot overshoot a limit.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use aster_forge_db::retry::RetryConfig;
use aster_forge_db::transaction::{InTransaction, with_transaction_retrying};
use aster_yggdrasil_model::entities::user_group;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{
    minecraft_profile_repo, minecraft_texture_repo, user_group_repo, user_group_repo::NewUserGroup,
};
use crate::errors::{AsterError, Result};
use crate::runtime::DatabaseRuntimeState;

/// Maximum number of characters accepted in a group name.
pub const GROUP_NAME_MAX_CHARS: usize = 64;
/// Name of the default group startup creates when no default exists.
pub const DEFAULT_GROUP_NAME: &str = "默认用户组";

/// Administrator-facing view of a user group.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct UserGroupInfo {
    /// Group identifier.
    pub id: i64,
    /// Display name.
    pub name: String,
    /// Maximum Minecraft profiles per member; `0` means unlimited.
    pub max_profiles: u64,
    /// Maximum textures per member; `0` means unlimited.
    pub max_textures: u64,
    /// Whether this is the default group every account falls back to.
    pub is_default: bool,
    /// Number of accounts whose effective group is this one.
    pub member_count: u64,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Creation time.
    pub created_at: DateTime<Utc>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Last change time.
    pub updated_at: DateTime<Utc>,
}

/// Payload for creating a user group.
#[derive(Debug, Clone)]
pub struct CreateUserGroupInput {
    /// Display name (trimmed; 1-64 characters).
    pub name: String,
    /// Maximum Minecraft profiles per member; `0` means unlimited.
    pub max_profiles: u64,
    /// Maximum textures per member; `0` means unlimited.
    pub max_textures: u64,
}

/// Payload for partially updating a user group; omitted fields keep their value.
#[derive(Debug, Clone, Default)]
pub struct UpdateUserGroupInput {
    /// Replacement display name.
    pub name: Option<String>,
    /// Replacement profile limit; `0` means unlimited.
    pub max_profiles: Option<u64>,
    /// Replacement texture limit; `0` means unlimited.
    pub max_textures: Option<u64>,
}

/// Effective quota limits for one account's group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserGroupLimits {
    /// Maximum Minecraft profiles; `0` means unlimited.
    pub max_profiles: u64,
    /// Maximum textures; `0` means unlimited.
    pub max_textures: u64,
}

/// Current quota limits and remaining slots for one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct UserQuotaInfo {
    /// Maximum Minecraft profiles allowed by the account's group; `0` means unlimited.
    pub max_profiles: u64,
    /// Maximum textures allowed by the account's group; `0` means unlimited.
    pub max_textures: u64,
    /// Minecraft profiles the account currently owns.
    pub used_profiles: u64,
    /// Texture assets currently counted against the account's limit.
    pub used_textures: u64,
    /// Profiles the account can still create; `null` when unlimited.
    pub remaining_profiles: Option<u64>,
    /// Textures the account can still upload; `null` when unlimited.
    pub remaining_textures: Option<u64>,
}

fn group_not_found(id: i64) -> AsterError {
    AsterError::record_not_found_code(
        AsterErrorCode::UserGroupNotFound,
        format!("user group #{id}"),
    )
}

fn group_name_taken() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::UserGroupNameTaken,
        "user group name already exists",
    )
}

fn default_group_protected() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::UserGroupDefaultProtected,
        "the default user group cannot be deleted",
    )
}

fn group_not_empty() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::UserGroupNotEmpty,
        "move every member out of the user group before deleting it",
    )
}

/// Trims and validates a group name.
fn normalize_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > GROUP_NAME_MAX_CHARS {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::UserGroupNameInvalid,
            format!("group name must be 1-{GROUP_NAME_MAX_CHARS} characters"),
        ));
    }
    Ok(name.to_string())
}

fn limit_to_storage(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| {
        AsterError::validation_error_code(
            AsterErrorCode::UserGroupQuotaInvalid,
            "quota limit is too large",
        )
    })
}

fn limit_from_storage(value: i64, group_id: i64) -> Result<u64> {
    u64::try_from(value).map_err(|_| {
        tracing::error!(group_id, value, "user group carries a negative quota limit");
        AsterError::internal_error(format!("user group #{group_id} has an invalid quota limit"))
    })
}

async fn group_info<C: sea_orm::ConnectionTrait>(
    db: &C,
    group: &user_group::Model,
) -> Result<UserGroupInfo> {
    Ok(UserGroupInfo {
        id: group.id,
        name: group.name.clone(),
        max_profiles: limit_from_storage(group.max_profiles, group.id)?,
        max_textures: limit_from_storage(group.max_textures, group.id)?,
        is_default: group.is_default,
        member_count: user_group_repo::count_members(db, group).await?,
        created_at: group.created_at,
        updated_at: group.updated_at,
    })
}

/// Ensures the default group exists, returning whether this call created it. Startup runs this
/// before serving requests, so every account without an explicit group has a group to resolve
/// to. The find and insert run in one write transaction, retried on a deadlock: two concurrent
/// starts on MySQL can deadlock on the unique name key instead of one losing with a duplicate
/// error. A duplicate-key loser re-reads the default: the winner's committed row, or the
/// original error when the name belongs to a non-default group.
pub async fn ensure_default_group(
    db: &sea_orm::DatabaseConnection,
    now: DateTime<Utc>,
) -> Result<bool> {
    match with_transaction_retrying(
        db,
        &RetryConfig::deadlock(),
        |attempt| {
            Box::pin(async move {
                let txn = attempt.txn;
                if user_group_repo::find_default(txn).await?.is_some() {
                    return Ok(false);
                }
                user_group_repo::create_default(txn, DEFAULT_GROUP_NAME, now).await?;
                Ok(true)
            })
        },
        AsterError::is_retryable_transaction,
    )
    .await
    {
        Ok(created) => Ok(created),
        Err(error)
            if error.database_error_kind()
                == Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint) =>
        {
            if user_group_repo::find_default(db).await?.is_some() {
                Ok(false)
            } else {
                Err(error)
            }
        }
        Err(error) => Err(error),
    }
}

/// Lists every group, the default first.
pub async fn list_groups<S>(state: &S) -> Result<Vec<UserGroupInfo>>
where
    S: DatabaseRuntimeState,
{
    let db = state.reader_db();
    let groups = user_group_repo::list_all(db).await?;
    let mut infos = Vec::with_capacity(groups.len());
    for group in &groups {
        infos.push(group_info(db, group).await?);
    }
    Ok(infos)
}

/// Loads one group's administrator view.
pub async fn get_group<S>(state: &S, id: i64) -> Result<UserGroupInfo>
where
    S: DatabaseRuntimeState,
{
    let db = state.reader_db();
    let group = user_group_repo::find_by_id(db, id)
        .await?
        .ok_or_else(|| group_not_found(id))?;
    group_info(db, &group).await
}

/// Creates a non-default group.
pub async fn create_group<S>(state: &S, input: CreateUserGroupInput) -> Result<UserGroupInfo>
where
    S: DatabaseRuntimeState,
{
    let name = normalize_name(&input.name)?;
    let max_profiles = limit_to_storage(input.max_profiles)?;
    let max_textures = limit_to_storage(input.max_textures)?;
    let now = state
        .clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)?;
    let group = user_group_repo::create(
        state.writer_db(),
        NewUserGroup {
            name: &name,
            max_profiles,
            max_textures,
            now,
        },
    )
    .await
    .map_err(|error| {
        if error.database_error_kind() == Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint)
        {
            tracing::debug!(reason = "name_taken", "user group create rejected");
            group_name_taken()
        } else {
            error
        }
    })?;
    let info = group_info(state.reader_db(), &group).await?;
    tracing::debug!(group_id = info.id, "user group created");
    Ok(info)
}

/// Partially updates a group's name and quotas. The default group is editable like any other.
pub async fn update_group<S>(
    state: &S,
    id: i64,
    input: UpdateUserGroupInput,
) -> Result<UserGroupInfo>
where
    S: DatabaseRuntimeState,
{
    let name = input.name.as_deref().map(normalize_name).transpose()?;
    let max_profiles = input.max_profiles.map(limit_to_storage).transpose()?;
    let max_textures = input.max_textures.map(limit_to_storage).transpose()?;
    let updated = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<user_group::Model> {
            let Some(existing) = user_group_repo::lock_by_id(txn, id).await? else {
                tracing::debug!(
                    group_id = id,
                    reason = "not_found",
                    "user group update rejected"
                );
                return Err(group_not_found(id));
            };
            let now = state.clock().now(&existing)?;
            let mut active: user_group::ActiveModel = existing.into_row().into();
            if let Some(name) = name {
                active.name_key = sea_orm::Set(user_group_repo::name_key(&name));
                active.name = sea_orm::Set(name);
            }
            if let Some(max_profiles) = max_profiles {
                active.max_profiles = sea_orm::Set(max_profiles);
            }
            if let Some(max_textures) = max_textures {
                active.max_textures = sea_orm::Set(max_textures);
            }
            active.updated_at = sea_orm::Set(now);
            user_group_repo::update(txn, active).await
        },
    )
    .await
    .map_err(|error| {
        if error.database_error_kind() == Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint)
        {
            tracing::debug!(
                group_id = id,
                reason = "name_taken",
                "user group update rejected"
            );
            group_name_taken()
        } else {
            error
        }
    })?;
    let info = group_info(state.reader_db(), &updated).await?;
    tracing::debug!(group_id = id, "user group updated");
    Ok(info)
}

/// Deletes a non-default group that has no members. A group with members is refused until
/// every account has been moved out of it. Returns the group as it looked before deletion for
/// the audit trail and response.
pub async fn delete_group<S>(state: &S, id: i64) -> Result<UserGroupInfo>
where
    S: DatabaseRuntimeState,
{
    aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<UserGroupInfo> {
            let Some(group) = user_group_repo::lock_by_id(txn, id).await? else {
                tracing::debug!(
                    group_id = id,
                    reason = "not_found",
                    "user group delete rejected"
                );
                return Err(group_not_found(id));
            };
            if group.is_default {
                tracing::debug!(
                    group_id = id,
                    reason = "default_group",
                    "user group delete rejected"
                );
                return Err(default_group_protected());
            }
            if user_group_repo::count_members(txn, &group).await? > 0 {
                tracing::debug!(
                    group_id = id,
                    reason = "not_empty",
                    "user group delete rejected"
                );
                return Err(group_not_empty());
            }
            let info = group_info(txn, &group).await?;
            if !user_group_repo::delete_by_id(txn, id).await? {
                return Err(group_not_found(id));
            }
            tracing::debug!(group_id = id, "deleted empty user group");
            Ok(info)
        },
    )
    .await
}

async fn default_limits<C: sea_orm::ConnectionTrait>(db: &C) -> Result<UserGroupLimits> {
    let group = user_group_repo::find_default(db).await?.ok_or_else(|| {
        tracing::error!("the default user group is missing");
        AsterError::internal_error("the default user group is missing")
    })?;
    limits_of(&group)
}

fn limits_of(group: &user_group::Model) -> Result<UserGroupLimits> {
    Ok(UserGroupLimits {
        max_profiles: limit_from_storage(group.max_profiles, group.id)?,
        max_textures: limit_from_storage(group.max_textures, group.id)?,
    })
}

/// Resolves the effective limits of an account's group; `None` (or a group that no longer
/// exists) falls back to the default group.
pub async fn limits_for_group<C: sea_orm::ConnectionTrait>(
    db: &C,
    group_id: Option<i64>,
) -> Result<UserGroupLimits> {
    if let Some(group_id) = group_id {
        if let Some(group) = user_group_repo::find_by_id(db, group_id).await? {
            return limits_of(&group);
        }
        tracing::warn!(
            group_id,
            "account references a missing user group; using the default group"
        );
    }
    default_limits(db).await
}

fn remaining_quota(max: u64, used: u64) -> Option<u64> {
    if max == 0 {
        None
    } else {
        Some(max.saturating_sub(used))
    }
}

/// Reads the account's effective group limits and its current usage, using the same counts the
/// profile and texture gates enforce.
pub async fn account_quotas<S: DatabaseRuntimeState>(
    state: &S,
    user_id: i64,
    group_id: Option<i64>,
) -> Result<UserQuotaInfo> {
    let db = state.reader_db();
    let limits = limits_for_group(db, group_id).await?;
    let used_profiles = minecraft_profile_repo::count_by_user_id(db, user_id).await?;
    let used_textures = minecraft_texture_repo::count_by_user_id(db, user_id).await?;
    Ok(UserQuotaInfo {
        max_profiles: limits.max_profiles,
        max_textures: limits.max_textures,
        used_profiles,
        used_textures,
        remaining_profiles: remaining_quota(limits.max_profiles, used_profiles),
        remaining_textures: remaining_quota(limits.max_textures, used_textures),
    })
}

/// Fails when the account already owns as many Minecraft profiles as its group allows.
///
/// Callers run this inside the write transaction that will insert the profile, after locking the
/// owner's `account_profiles` row.
pub async fn ensure_profile_slot_in<T: InTransaction>(
    txn: &T,
    user_id: i64,
    group_id: Option<i64>,
) -> Result<()> {
    let limits = limits_for_group(txn, group_id).await?;
    if limits.max_profiles == 0 {
        return Ok(());
    }
    let count = minecraft_profile_repo::count_by_user_id(txn, user_id).await?;
    if count >= limits.max_profiles {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::MinecraftProfileLimitExceeded,
            "Minecraft profile limit reached",
        ));
    }
    Ok(())
}

/// Fails when the account already owns as many textures as its group allows.
///
/// Callers run this inside the write transaction that will insert a new texture row, after
/// locking the owner's `account_profiles` row and after the content-fingerprint reuse check.
pub async fn ensure_texture_slot_in<T: InTransaction>(
    txn: &T,
    user_id: i64,
    group_id: Option<i64>,
) -> Result<()> {
    let limits = limits_for_group(txn, group_id).await?;
    if limits.max_textures == 0 {
        return Ok(());
    }
    let count = minecraft_texture_repo::count_by_user_id(txn, user_id).await?;
    if count >= limits.max_textures {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::MinecraftTextureLimitExceeded,
            "texture upload limit reached",
        ));
    }
    Ok(())
}
