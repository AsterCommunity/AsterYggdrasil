//! Yggdrasil's rule on administrators, the product's word in Forge's account hooks
//! (`may_administer_in`): the last active administrator is never disabled,
//! demoted or deleted. No account is special otherwise: administrators manage each other.
//!
//! One decision ([`judge`]) over one standing ([`AdministratorStanding`]), read under the locks
//! ([`standing_in`]): Forge's administrator lock holds the actor and the target, then every
//! administrator's profile row is locked in ascending id order, so two changes that could each
//! remove an administrator serialize and neither decides on a count the other is changing.

use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::lifecycle::{AdminChange, Permission};
use aster_forge_auth::accounts::{AccountStatus, AccountStore};
use aster_forge_db::transaction::InTransaction;

use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};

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
    /// The target is the last active administrator.
    LastAdministrator,
}

impl From<GuardVerdict> for Permission {
    /// The verdict as the answer of Forge's account hooks: a last administrator is refused (Forge
    /// audits the refusal and writes nothing else).
    fn from(verdict: GuardVerdict) -> Self {
        match verdict {
            GuardVerdict::Allowed => Self::Allowed,
            GuardVerdict::LastAdministrator => Self::Refused,
        }
    }
}

/// Whether `action` may be done to a target of `standing`. Every action is guarded alike: each
/// one takes an active administrator away.
pub(crate) const fn judge(standing: AdministratorStanding, _action: GuardedAction) -> GuardVerdict {
    match standing {
        AdministratorStanding::Active { others: 0 } => GuardVerdict::LastAdministrator,
        AdministratorStanding::Active { .. } | AdministratorStanding::Unguarded => {
            GuardVerdict::Allowed
        }
    }
}

/// The guarded action an administrator's change through Forge's administration is, if any: only
/// disabling takes an administrator away (a demotion is Yggdrasil's own role change, and a
/// deletion is its own request).
pub(crate) const fn guarded_change(change: &AdminChange<'_>) -> Option<GuardedAction> {
    match change {
        AdminChange::Status(AccountStatus::Disabled) => Some(GuardedAction::Disable),
        AdminChange::PasswordChange(_)
        | AdminChange::TemporaryPassword(..)
        | AdminChange::Status(_)
        | AdminChange::EndSessions
        | AdminChange::Activate
        | AdminChange::Prove
        | AdminChange::Unprove
        | AdminChange::RemoveSecondFactor
        | AdminChange::Rename(_)
        | AdminChange::Email(_) => None,
    }
}

/// The verdict on `action` to `target` now, decided under the locks: the answer of the account
/// hook (`may_administer_in`) and of the role change.
pub(crate) async fn verdict_in<T: InTransaction>(
    txn: &T,
    accounts: &AccountStore,
    target: AccountId,
    action: GuardedAction,
) -> Result<GuardVerdict> {
    let standing = standing_in(txn, accounts, target).await?;
    let verdict = judge(standing, action);
    if verdict == GuardVerdict::LastAdministrator {
        tracing::debug!(
            user_id = target.get(),
            action = action_name(action),
            reason = "last_administrator",
            "administrative guard rejected action"
        );
    }
    Ok(verdict)
}

const fn action_name(action: GuardedAction) -> &'static str {
    match action {
        GuardedAction::Disable => "disable",
        GuardedAction::Demote => "demote",
        GuardedAction::Delete => "delete",
    }
}

/// Reads `target`'s standing in `txn`, after Forge's lock of the target (and the actor): locks
/// every administrator's profile row, then reads their accounts to count the active ones.
pub(crate) async fn standing_in<T: InTransaction>(
    txn: &T,
    accounts: &AccountStore,
    target: AccountId,
) -> Result<AdministratorStanding> {
    let administrators = account_profile_repo::lock_administrators(txn).await?;
    if !administrators.iter().any(|id| **id == target.get()) {
        return Ok(AdministratorStanding::Unguarded);
    }
    let ids: Vec<AccountId> = administrators
        .iter()
        .map(|id| AccountId::new(**id))
        .collect();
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
