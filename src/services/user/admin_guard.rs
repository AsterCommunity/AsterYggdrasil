//! Yggdrasil's rule on administrators, the product's word in Forge's account hooks
//! (`may_administer_in`, `may_delete_in`) and in its own role change: the protected administrator
//! is never disabled, demoted or deleted, and neither is the last active administrator.
//!
//! One decision ([`judge`]) over one standing ([`AdministratorStanding`]), read under the locks
//! ([`standing_in`]): Forge's administrator lock holds the actor and the target, then every
//! administrator's profile row is locked in ascending id order, so two changes that could each
//! remove an administrator serialize and neither decides on a count the other is changing.

use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::{AccountStatus, AccountStore};
use aster_forge_db::transaction::InTransaction;

use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};

/// The protected administrator: the account first-run setup created (`POST /auth/setup` gives
/// the first account id 1, and the account import keeps ids). Its role and status never change
/// and it is never deleted, so an instance always keeps the administrator who installed it.
// TODO(protected-administrator): placeholder pending the maintainer's decision between dropping
// the protected administrator (last-administrator rule only), a protected flag on
// `account_profiles`, or keeping id 1. This constant and `AdministratorStanding::Protected` are
// the only places that decide it; every other caller goes through `judge`.
pub(crate) const PROTECTED_ADMINISTRATOR: AccountId = AccountId::new(1);

/// An administrative action that can take an administrator away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GuardedAction {
    /// The account is disabled.
    Disable,
    /// The account loses the administrator role.
    Demote,
    /// The account is deleted.
    Delete,
}

/// The target of a [`GuardedAction`], as read under the locks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdministratorStanding {
    /// The [`PROTECTED_ADMINISTRATOR`].
    Protected,
    /// An active administrator, with the number of other active administrators.
    Active {
        /// Active administrators other than the target.
        others: usize,
    },
    /// Anyone else: not an administrator, or a disabled one.
    Unguarded,
}

/// What [`judge`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GuardVerdict {
    /// The action may go ahead.
    Allowed,
    /// The target is the protected administrator.
    ProtectedAdministrator,
    /// The target is the last active administrator.
    LastAdministrator,
}

impl GuardVerdict {
    /// The refusal as the product's error; `Ok` for [`Self::Allowed`].
    pub(crate) fn into_result(self) -> Result<()> {
        match self {
            Self::Allowed => Ok(()),
            Self::ProtectedAdministrator => Err(AsterError::auth_forbidden(
                "the protected administrator's role and status cannot change, and it cannot be \
                 deleted",
            )),
            Self::LastAdministrator => Err(AsterError::auth_forbidden(
                "the last active administrator cannot be disabled, demoted or deleted",
            )),
        }
    }
}

/// Whether `action` may be done to a target of `standing`. Every action is guarded alike: each
/// one takes an active administrator away.
pub(crate) const fn judge(standing: AdministratorStanding, _action: GuardedAction) -> GuardVerdict {
    match standing {
        AdministratorStanding::Protected => GuardVerdict::ProtectedAdministrator,
        AdministratorStanding::Active { others: 0 } => GuardVerdict::LastAdministrator,
        AdministratorStanding::Active { .. } | AdministratorStanding::Unguarded => {
            GuardVerdict::Allowed
        }
    }
}

/// Reads `target`'s standing in `txn`, after Forge's lock of the target (and the actor): locks
/// every administrator's profile row, then reads their accounts to count the active ones.
pub(crate) async fn standing_in<T: InTransaction>(
    txn: &T,
    accounts: &AccountStore,
    target: AccountId,
) -> Result<AdministratorStanding> {
    if target == PROTECTED_ADMINISTRATOR {
        return Ok(AdministratorStanding::Protected);
    }
    let administrators = account_profile_repo::lock_administrators(txn).await?;
    if !administrators.contains(&target.get()) {
        return Ok(AdministratorStanding::Unguarded);
    }
    let ids: Vec<AccountId> = administrators.into_iter().map(AccountId::new).collect();
    let read = accounts
        .find_many_in(txn, &ids)
        .await
        .map_err(AsterError::from)?;
    let active = |id: AccountId| {
        read.items
            .iter()
            .any(|account| account.id() == id && account.status() == AccountStatus::Active)
    };
    if !active(target) {
        return Ok(AdministratorStanding::Unguarded);
    }
    let others = ids.iter().filter(|&&id| id != target && active(id)).count();
    Ok(AdministratorStanding::Active { others })
}

#[cfg(test)]
mod tests;
