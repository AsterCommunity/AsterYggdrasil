//! Administrator account management: the listing and reads, and the writes through Forge's
//! administration (`AccountFlows::administer_in`, `AccountFlows::delete_account_in`).
//!
//! Forge holds the account (name, address, password, status, session version); Yggdrasil holds
//! its role and operator scopes on `account_profiles`. Every write locks the target and the
//! acting administrator first (`AccountStore::lock_for_admin`), so Yggdrasil's rule on
//! administrators (`super::admin_guard`) is judged on rows nobody else is changing.

mod create;
mod delete;
mod update;

use std::collections::{BTreeMap, HashMap};

use aster_forge_api::SortOrder;
use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit};
use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::{
    Account, AccountCursor, AccountFilter, AccountOrder, AccountPageQuery, AccountScope,
    AccountSearch, AccountSortValue, AccountStatus, EmailStanding, PAGE_LIMIT_MAX, StandingKind,
};
use aster_yggdrasil_model::entities::account_profile;
use aster_yggdrasil_model::types::permission::{PermissionId, PermissionKind, PermissionRegistry};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{
    account_profile_repo, minecraft_profile_repo, user_group_repo, user_operator_scope_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::user::account::{AccountUser, UserEmailStanding};
use crate::services::user::profile::{self, AvatarAudience, UserProfileInfo};

pub use create::create_user;
pub use delete::delete_user;
pub(in crate::services::user) use update::sign_in_again;
pub use update::{revoke_user_sessions, update_user};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Administrator-facing view of an account.
pub struct AdminUserInfo {
    /// Account identifier.
    pub id: i64,
    /// Username (lowercase).
    pub username: String,
    /// Normalized address.
    pub email: String,
    /// Who stands behind the address.
    pub email_standing: UserEmailStanding,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    /// When the owner proved the address, if they did.
    pub email_verified_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Account role (`user`, `operator` or `admin`).
    pub role: UserRole,
    /// Scoped permissions; populated only for operators.
    pub operator_scopes: Vec<PermissionId>,
    /// Account status (`active` or `disabled`).
    pub status: UserStatus,
    /// Whether the next sign-in must set a new password.
    pub must_change_password: bool,
    /// Moves whenever every session of the account ends.
    pub session_version: u64,
    /// Number of Minecraft profiles owned by the account.
    pub profile_count: u64,
    /// Effective user group identifier (the default group when none is assigned).
    pub group_id: i64,
    /// Effective user group display name.
    pub group_name: String,
    /// Display profile summary including the avatar for admin viewing.
    pub profile: UserProfileInfo,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Account creation time.
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Last change of the account's Yggdrasil profile.
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Result of creating an account; carries the one-time temporary password when the server
/// generated one, omitted from serialization otherwise.
pub struct CreateAdminUserOutput {
    /// The newly created account view.
    pub user: AdminUserInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Plaintext temporary password shown exactly once, only when no password was supplied in
    /// the request.
    pub generated_password: Option<String>,
}

#[derive(Debug, Clone)]
/// Payload for creating an account from the admin panel.
pub struct AdminCreateUserInput {
    /// Username; validated and lowercased by Forge's username rules.
    pub username: String,
    /// Address; normalized before insert.
    pub email: String,
    /// Initial password; when blank or omitted a temporary password is generated and a password
    /// change is due.
    pub password: Option<String>,
    /// Requested role; supplying operator scopes downgrades an `admin` request to an operator
    /// with those scopes.
    pub role: UserRole,
    /// Requested operator scopes; ignored (cleared) for plain users.
    pub operator_scopes: Option<Vec<PermissionId>>,
    /// Initial account status.
    pub status: UserStatus,
    /// Require a password change at the next sign-in; forced on when the server generated the
    /// password.
    pub must_change_password: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// The account an administrator deleted. Its sessions, launcher sessions, passkeys and linked
/// sign-ins end in the same transaction; its Minecraft profiles, textures and avatar are removed
/// afterwards by the purge task.
pub struct DeleteAdminUserOutput {
    /// Snapshot of the account just before deletion.
    pub user: AdminUserInfo,
}

/// The administrator's explicit action on an account's email standing (`PATCH`'s
/// `email_standing`): two actions, not a boolean — proving and withdrawing the proof are
/// different decisions with different effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum AdminEmailStandingAction {
    /// Assert the address proven from any standing (an account awaiting activation leaves its
    /// wait and window). Nothing else moves: no sessions end, no links end, no notice is mailed.
    Prove,
    /// Withdraw the proof: proven becomes unchecked, `email_verified_at` is cleared, every
    /// session and every outstanding reset and email-change link ends. Sign-in stays open —
    /// locking the account out is a disable, not an unprove.
    Unprove,
}

#[derive(Debug, Clone, Default)]
/// Payload for partially updating an account; omitted fields keep their current value.
pub struct AdminUpdateUserInput {
    /// Replacement username.
    pub username: Option<String>,
    /// Replacement address.
    pub email: Option<String>,
    /// A temporary password; a password change becomes due and every session ends.
    pub password: Option<String>,
    /// Replacement role; supplying operator scopes downgrades an `admin` request to an operator
    /// with those scopes.
    pub role: Option<UserRole>,
    /// Replacement operator scopes applied wholesale when provided.
    pub operator_scopes: Option<Vec<PermissionId>>,
    /// Replacement status; disabling ends every session.
    pub status: Option<UserStatus>,
    /// `true` requires a password change at the next sign-in, `false` clears a required one;
    /// either ends every session when it changes something.
    pub must_change_password: Option<bool>,
    /// `true` activates an account awaiting activation without its mail (its address becomes
    /// assumed); any other account is left as it is.
    pub activate: Option<bool>,
    /// An explicit action on the address's standing; it cannot be combined with an address
    /// change or an activation (one decision of the standing per batch).
    pub email_standing: Option<AdminEmailStandingAction>,
    /// Moves the account to this user group; the default group is stored as no explicit
    /// membership.
    pub user_group_id: Option<i64>,
}

#[derive(Debug, Clone, Default)]
/// Optional filters narrowing the admin account listing.
pub struct AdminUserListFilters {
    /// Matched against usernames and addresses.
    pub keyword: Option<String>,
    /// Restrict the listing to this role.
    pub role: Option<UserRole>,
    /// Restrict the listing to this status.
    pub status: Option<UserStatus>,
    /// Restrict the listing to accounts whose address has this standing.
    pub standing: Option<UserEmailStanding>,
}

/// Forge's status of a product status.
pub(crate) const fn account_status(status: UserStatus) -> AccountStatus {
    match status {
        UserStatus::Active => AccountStatus::Active,
        UserStatus::Disabled => AccountStatus::Disabled,
    }
}

/// The product status of Forge's status.
pub(crate) const fn user_status(status: AccountStatus) -> UserStatus {
    match status {
        AccountStatus::Active => UserStatus::Active,
        AccountStatus::Disabled => UserStatus::Disabled,
    }
}

fn role_and_scopes(
    registry: &PermissionRegistry,
    requested_role: UserRole,
    requested_scopes: Option<Vec<PermissionId>>,
) -> Result<(UserRole, Vec<PermissionId>)> {
    match requested_scopes {
        Some(scopes) => {
            validate_admin_area_permissions(registry, &scopes)?;
            match requested_role {
                UserRole::Admin | UserRole::Operator => Ok((UserRole::Operator, scopes)),
                UserRole::User => Ok((UserRole::User, Vec::new())),
            }
        }
        None => Ok((requested_role, Vec::new())),
    }
}

/// Rejects the grant unless every identifier is registered and names an admin-panel area;
/// player capabilities cannot be granted to staff.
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
                AsterErrorCode::PermissionNotAdminArea,
                format!("permission '{scope}' is not an admin-panel permission"),
            ));
        }
    }
    Ok(())
}

/// A page of live accounts, newest first, filtered by keyword (username or address), role and
/// status, with the number of accounts the filters keep.
pub async fn list_users<S>(
    state: &S,
    limit: PageLimit,
    filters: AdminUserListFilters,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> Result<CursorPage<AdminUserInfo, DateTimeIdCursor>>
where
    S: SharedRuntimeState,
{
    let limit = limit.at_most(PAGE_LIMIT_MAX);
    let filter = AccountFilter {
        status: filters.status.map(account_status),
        standing: filters.standing.map(StandingKind::from),
        search: filters
            .keyword
            .as_deref()
            .and_then(AccountSearch::username_or_email),
    };
    let scope = || {
        filters.role.map(|role| {
            AccountScope::ids(
                account_profile::Entity::find().filter(account_profile::Column::Role.eq(role)),
                account_profile::Column::Id,
            )
        })
    };
    let cursor = cursor.map(|(created_at, id)| AccountCursor {
        direction: SortOrder::Desc,
        value: AccountSortValue::CreatedAt(created_at),
        id: AccountId::new(id),
    });
    let accounts = state.accounts().accounts();
    let db = state.reader_db();
    let total = accounts.count_in(db, &filter, scope()).await?;
    let page = accounts
        .page_in(
            db,
            AccountPageQuery {
                filter: &filter,
                scope: scope(),
                order: AccountOrder::default(),
                limit,
                cursor: cursor.as_ref(),
            },
        )
        .await?;
    if !page.unreadable.is_empty() {
        tracing::warn!(
            unreadable = page.unreadable.len(),
            "admin user listing skipped account rows Forge cannot read"
        );
    }
    let next_cursor = page.next_cursor.and_then(|next| match next.value {
        AccountSortValue::CreatedAt(value) => Some(DateTimeIdCursor {
            value,
            id: next.id.get(),
        }),
        AccountSortValue::Id
        | AccountSortValue::Username(_)
        | AccountSortValue::Email(_)
        | AccountSortValue::Status(_) => None,
    });
    let items = hydrate_users(state, page.items).await?;
    tracing::debug!(returned = items.len(), total, "admin users listed");
    Ok(CursorPage::new(items, total, limit.get(), next_cursor))
}

/// Loads one live account with the same summaries as the listing.
pub async fn get_user<S>(state: &S, id: i64) -> Result<AdminUserInfo>
where
    S: SharedRuntimeState,
{
    let account = find_account(state, id).await?;
    single(hydrate_users(state, vec![account]).await?)
}

/// Guards account-scoped listings: the standard not-found error when no live account has `id`.
pub async fn ensure_user_exists<S>(state: &S, user_id: i64) -> Result<()>
where
    S: SharedRuntimeState,
{
    find_account(state, user_id).await.map(|_| ())
}

async fn find_account<S>(state: &S, id: i64) -> Result<Account>
where
    S: SharedRuntimeState,
{
    state
        .accounts()
        .accounts()
        .find_in(state.reader_db(), AccountId::new(id))
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found_code(AsterErrorCode::UserNotFound, format!("user #{id}"))
        })
}

fn single(users: Vec<AdminUserInfo>) -> Result<AdminUserInfo> {
    users
        .into_iter()
        .next()
        .ok_or_else(|| AsterError::internal_error("admin user hydration returned no item"))
}

/// Reads the product rows of `accounts` (profiles, operator scopes, Minecraft profile counts)
/// and assembles their administrator views. An account without a profile row is not
/// Yggdrasil's; it shows as a plain user.
async fn hydrate_users<S>(state: &S, accounts: Vec<Account>) -> Result<Vec<AdminUserInfo>>
where
    S: SharedRuntimeState,
{
    let ids: Vec<i64> = accounts.iter().map(|account| account.id().get()).collect();
    let db = state.reader_db();
    let mut profiles = account_profile_repo::find_by_ids(db, &ids).await?;
    let profile_counts = minecraft_profile_repo::count_by_user_ids(db, &ids).await?;
    let scopes = user_operator_scope_repo::list_for_user_ids(db, &ids).await?;
    let groups = user_group_repo::list_all(db).await?;
    let default_group = groups
        .iter()
        .find(|group| group.is_default)
        .ok_or_else(|| {
            tracing::error!("the default user group is missing");
            AsterError::internal_error("the default user group is missing")
        })?;
    let group_names = groups
        .iter()
        .map(|group| (group.id, group.name.as_str()))
        .collect::<HashMap<_, _>>();
    let gravatar_base_url = profile::resolve_gravatar_base_url(state);
    let mut users = Vec::with_capacity(accounts.len());
    for account in accounts {
        let id = account.id().get();
        // Every account Yggdrasil creates or imported has its profile row; one without it is set
        // aside rather than failing the whole page.
        let Some(profile) = profiles.remove(&id) else {
            tracing::warn!(
                account_id = id,
                "account without a profile row left out of the users list"
            );
            continue;
        };
        let (group_id, group_name) = profile
            .user_group_id
            .and_then(|group_id| {
                group_names
                    .get(&group_id)
                    .map(|name| (group_id, (*name).to_owned()))
            })
            .unwrap_or_else(|| (default_group.id, default_group.name.clone()));
        let user = AccountUser::new(account, profile)?;
        users.push(admin_info(
            &user,
            &profile_counts,
            &scopes,
            &gravatar_base_url,
            (group_id, group_name),
        ));
    }
    Ok(users)
}

fn admin_info(
    user: &AccountUser,
    profile_counts: &HashMap<i64, u64>,
    scopes: &BTreeMap<i64, Vec<PermissionId>>,
    gravatar_base_url: &str,
    (group_id, group_name): (i64, String),
) -> AdminUserInfo {
    let (id, account, role) = (user.id(), user.account(), user.role());
    let standing = account.standing();
    AdminUserInfo {
        id,
        username: account.username().to_owned(),
        email: account.email().to_owned(),
        email_standing: user.email_standing(),
        email_verified_at: match standing {
            EmailStanding::Proven { at } => Some(at),
            EmailStanding::AwaitingActivation
            | EmailStanding::Unchecked
            | EmailStanding::Assumed => None,
        },
        role,
        operator_scopes: match role {
            UserRole::Operator => scopes.get(&id).cloned().unwrap_or_default(),
            UserRole::Admin | UserRole::User => Vec::new(),
        },
        status: user_status(account.status()),
        must_change_password: account.must_change_password(),
        session_version: account.session_version().value(),
        profile_count: profile_counts.get(&id).copied().unwrap_or(0),
        group_id,
        group_name,
        profile: profile::build_profile_info(user, AvatarAudience::AdminUser, gravatar_base_url),
        created_at: account.created_at(),
        updated_at: user.profile().updated_at,
    }
}
