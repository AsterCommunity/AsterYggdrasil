//! A Yggdrasil user: Forge's account (identity, address, password, status) with Yggdrasil's
//! profile row (role, display name, avatar). The one type services and routes pass around for a
//! user; it replaces the template's old `users` row.

use std::collections::HashMap;

use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::{
    Account, AccountStatus, AccountStore, EmailStanding, StandingKind,
};
use aster_yggdrasil_model::entities::account_profile;
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use sea_orm::ConnectionTrait;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};

/// Who stands behind an account's address: shown to its owner (`/auth/me`) and to
/// administrators, and the administrators' filter value for the user list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum UserEmailStanding {
    /// Registered and not activated yet: cannot sign in.
    AwaitingActivation,
    /// Nobody vouched for the address.
    Unchecked,
    /// Accepted without a mail (the first administrator at setup, or an administrator created or
    /// activated the account).
    Assumed,
    /// Proven by its owner.
    Proven,
}

impl From<StandingKind> for UserEmailStanding {
    fn from(kind: StandingKind) -> Self {
        match kind {
            StandingKind::AwaitingActivation => Self::AwaitingActivation,
            StandingKind::Unchecked => Self::Unchecked,
            StandingKind::Assumed => Self::Assumed,
            StandingKind::Proven => Self::Proven,
        }
    }
}

impl From<UserEmailStanding> for StandingKind {
    fn from(standing: UserEmailStanding) -> Self {
        match standing {
            UserEmailStanding::AwaitingActivation => Self::AwaitingActivation,
            UserEmailStanding::Unchecked => Self::Unchecked,
            UserEmailStanding::Assumed => Self::Assumed,
            UserEmailStanding::Proven => Self::Proven,
        }
    }
}

/// An account with its profile row, read together.
#[derive(Clone, Debug)]
pub struct AccountUser {
    account: Account,
    profile: account_profile::Model,
}

impl AccountUser {
    /// Pairs an account with its profile row.
    ///
    /// # Errors
    ///
    /// An internal error when the row belongs to another account.
    pub fn new(account: Account, profile: account_profile::Model) -> Result<Self> {
        if account.id().get() != profile.id {
            return Err(AsterError::internal_error(format!(
                "profile row #{} paired with account #{}",
                profile.id,
                account.id().get()
            )));
        }
        Ok(Self { account, profile })
    }

    /// Reads account `id` and its profile row; `None` when either is missing (a deleted account,
    /// or an account that is not Yggdrasil's).
    ///
    /// # Errors
    ///
    /// The store's or the repository's database error.
    pub async fn find<C: ConnectionTrait>(
        conn: &C,
        accounts: &AccountStore,
        id: AccountId,
    ) -> Result<Option<Self>> {
        let Some(account) = accounts.find_in(conn, id).await? else {
            return Ok(None);
        };
        let Some(profile) = account_profile_repo::find_by_id(conn, id.get()).await? else {
            return Ok(None);
        };
        Self::new(account, profile).map(Some)
    }

    /// Reads the accounts `ids` with their profile rows, keyed by id; an id whose account or
    /// profile row is missing is left out.
    ///
    /// # Errors
    ///
    /// The store's or the repository's database error.
    pub async fn find_many<C: ConnectionTrait>(
        conn: &C,
        accounts: &AccountStore,
        ids: &[i64],
    ) -> Result<HashMap<i64, Self>> {
        let account_ids: Vec<AccountId> = ids.iter().copied().map(AccountId::new).collect();
        let read = accounts.find_many_in(conn, &account_ids).await?;
        let mut profiles = account_profile_repo::find_by_ids(conn, ids).await?;
        read.items
            .into_iter()
            .filter_map(|account| {
                let profile = profiles.remove(&account.id().get())?;
                Some(Self::new(account, profile).map(|user| (user.id(), user)))
            })
            .collect()
    }

    /// The account's internal id, as Yggdrasil's tables key it.
    #[must_use]
    pub const fn id(&self) -> i64 {
        self.account.id().get()
    }

    /// The account's id as Forge types it.
    #[must_use]
    pub const fn account_id(&self) -> AccountId {
        self.account.id()
    }

    /// The canonical (lowercase) username.
    #[must_use]
    pub fn username(&self) -> &str {
        self.account.username()
    }

    /// The normalized address.
    #[must_use]
    pub fn email(&self) -> &str {
        self.account.email()
    }

    /// Who stands behind the address.
    #[must_use]
    pub fn email_standing(&self) -> UserEmailStanding {
        self.account.standing().kind().into()
    }

    /// Whether a change of the address waits for its confirmation link.
    #[must_use]
    pub const fn email_change_pending(&self) -> bool {
        self.account.has_pending_email()
    }

    /// Whether the account still waits for its activation.
    #[must_use]
    pub const fn awaiting_activation(&self) -> bool {
        matches!(self.account.standing(), EmailStanding::AwaitingActivation)
    }

    /// Active or disabled.
    #[must_use]
    pub const fn status(&self) -> AccountStatus {
        self.account.status()
    }

    /// Active or disabled, as Yggdrasil's API names it.
    #[must_use]
    pub const fn user_status(&self) -> UserStatus {
        match self.account.status() {
            AccountStatus::Active => UserStatus::Active,
            AccountStatus::Disabled => UserStatus::Disabled,
        }
    }

    /// Whether a password change is due before anything else.
    #[must_use]
    pub const fn must_change_password(&self) -> bool {
        self.account.must_change_password()
    }

    /// Whether the account has a local password (an account an external provider created
    /// starts without one).
    #[must_use]
    pub const fn has_password(&self) -> bool {
        self.account.has_password()
    }

    /// The role.
    #[must_use]
    pub const fn role(&self) -> UserRole {
        self.profile.role
    }

    /// The account's user group id; `None` means the default group.
    #[must_use]
    pub const fn user_group_id(&self) -> Option<i64> {
        self.profile.user_group_id
    }

    /// Forge's account.
    #[must_use]
    pub const fn account(&self) -> &Account {
        &self.account
    }

    /// Yggdrasil's profile row.
    #[must_use]
    pub const fn profile(&self) -> &account_profile::Model {
        &self.profile
    }
}
