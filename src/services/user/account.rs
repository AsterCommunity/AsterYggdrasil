//! A Yggdrasil user: Forge's account (identity, address, password, status) with Yggdrasil's
//! profile row (role, display name, avatar). The one type services and routes pass around for a
//! user; it replaces the legacy `users` row.

use std::collections::HashMap;

use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::{Account, AccountStatus, AccountStore, EmailStanding};
use aster_yggdrasil_model::entities::account_profile;
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use sea_orm::ConnectionTrait;

use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};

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

    /// Whether the owner proved the address.
    #[must_use]
    pub const fn email_verified(&self) -> bool {
        matches!(self.account.standing(), EmailStanding::Proven { .. })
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

    /// The role.
    #[must_use]
    pub const fn role(&self) -> UserRole {
        self.profile.role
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
