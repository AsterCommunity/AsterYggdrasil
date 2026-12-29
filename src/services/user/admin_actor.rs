//! Who may administer whom. An administrator (or the server's command line) manages every
//! account, its own included, and is the only one who changes roles and permissions; administrators
//! manage each other, and only the last active administrator is protected (`admin_guard`). An
//! operator manages ordinary users only: never another operator, an administrator or its own
//! account (which it changes in its personal settings), never a role or a permission, and it
//! creates and invites ordinary users only.
//!
//! One decision ([`may`]) over the actor's standing and the act, both read under Forge's
//! administrative lock, which holds the acting and the target account: a role changes only under
//! the lock of its account, so neither role can change while the decision stands. Forge asks
//! through `may_administer_in`; the writes Forge's administration doesn't carry (a role, the role of
//! a created account, a ban) ask [`ensure_in`] in the same transaction.

use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::AdminActor;
use aster_forge_auth::sessions::Actor;
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::types::user::UserRole;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::account_profile_repo;
use crate::errors::{AsterError, Result};

/// What the acting account may be, by its role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActorStanding {
    /// An administrator, or the server's command line.
    Administrator,
    /// An operator: the route's guard checked its admin areas.
    Operator,
    /// Anyone else (an account no longer an administrator or an operator): may do nothing.
    Other,
}

/// An administrative act, with what the rule reads of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdminAct {
    /// Change, disable, delete, sign out or ban an account of role `target`.
    Manage {
        /// The account's role, read under the lock.
        target: UserRole,
    },
    /// Change an account's role or operator permissions.
    AssignRights,
    /// Create an account of role `role`.
    Create {
        /// The new account's role.
        role: UserRole,
    },
    /// Invite an address: the invitee becomes an ordinary user.
    Invite,
    /// Release the name of a deleted account.
    ReleaseName,
}

/// Whether an actor of `standing` may do `act`.
pub(crate) const fn may(standing: ActorStanding, act: AdminAct) -> bool {
    match standing {
        ActorStanding::Administrator => true,
        ActorStanding::Operator => matches!(
            act,
            AdminAct::Manage {
                target: UserRole::User
            } | AdminAct::Create {
                role: UserRole::User
            } | AdminAct::Invite
        ),
        ActorStanding::Other => false,
    }
}

/// The judged actor of a request: Forge's `AdminActor`, which `may_administer_in` gets.
pub(crate) fn admin_actor(actor: &Actor<'_>) -> AdminActor {
    match actor {
        Actor::Session(proof) => AdminActor::Account(proof.account()),
        Actor::Offline => AdminActor::Offline,
    }
}

/// `actor`'s standing, read in the transaction that holds its account.
///
/// # Errors
///
/// An internal error when the live account has no profile row, and the database error.
pub(crate) async fn standing_in<T: InTransaction>(
    txn: &T,
    actor: AdminActor,
) -> Result<ActorStanding> {
    let AdminActor::Account(id) = actor else {
        return Ok(ActorStanding::Administrator);
    };
    Ok(standing_of(role_in(txn, id).await?))
}

/// The standing an account of `role` acts with.
const fn standing_of(role: UserRole) -> ActorStanding {
    match role {
        UserRole::Admin => ActorStanding::Administrator,
        UserRole::Operator => ActorStanding::Operator,
        UserRole::User => ActorStanding::Other,
    }
}

/// The role of the live account `id`, read in the transaction that holds it.
///
/// # Errors
///
/// An internal error when the live account has no profile row (an inconsistent database), and
/// the database error.
pub(crate) async fn role_in<T: InTransaction>(txn: &T, id: AccountId) -> Result<UserRole> {
    account_profile_repo::find_by_id(txn, id.get())
        .await?
        .map(|profile| profile.role)
        .ok_or_else(|| {
            AsterError::internal_error(format!("live account #{} has no profile row", id.get()))
        })
}

/// Refuses `act` by `actor` unless [`may`] allows it, in the transaction that holds the actor.
///
/// # Errors
///
/// `403 forbidden` when the act is not the actor's to do, and the database error.
pub(crate) async fn ensure_in<T: InTransaction>(
    txn: &T,
    actor: &Actor<'_>,
    act: AdminAct,
) -> Result<()> {
    if may(standing_in(txn, admin_actor(actor)).await?, act) {
        Ok(())
    } else {
        tracing::debug!(?act, "administrative actor rejected");
        Err(not_permitted())
    }
}

/// Who writes an account's resource (a Minecraft profile, its textures, a wardrobe texture): its
/// owner, or staff through an admin route, who manage it as they manage its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceWriter {
    /// The owner, in its own session.
    Owner,
    /// A staff account, judged by `may` against the owner's role.
    Staff(AccountId),
}

impl ResourceWriter {
    /// Refuses the write unless [`may`] lets the writer manage every account of `owners`: for
    /// staff, the profile rows of the staff account and of the owners are locked in ascending id
    /// order (before the resources', as the account purge locks them) and their roles read, so
    /// neither role changes before the resource's transaction ends. The owner passes.
    ///
    /// # Errors
    ///
    /// `403 forbidden` when an owner is not the staff account's to manage, an internal error for
    /// an account without its profile row, and the database error.
    pub(crate) async fn ensure_in<T: InTransaction>(self, txn: &T, owners: &[i64]) -> Result<()> {
        let Self::Staff(actor) = self else {
            return Ok(());
        };
        let mut ids: Vec<i64> = owners.iter().copied().chain([actor.get()]).collect();
        ids.sort_unstable();
        ids.dedup();
        let mut roles = Vec::with_capacity(ids.len());
        for id in ids {
            let profile = account_profile_repo::lock_by_id(txn, id)
                .await?
                .ok_or_else(|| {
                    AsterError::internal_error(format!("live account #{id} has no profile row"))
                })?;
            roles.push((id, profile.role));
        }
        let role_of = |id: i64| {
            roles
                .iter()
                .find(|(row, _)| *row == id)
                .map(|(_, role)| *role)
        };
        let standing = role_of(actor.get()).map_or(ActorStanding::Other, standing_of);
        for owner in owners {
            let Some(target) = role_of(*owner) else {
                return Err(not_permitted());
            };
            if !may(standing, AdminAct::Manage { target }) {
                return Err(not_permitted());
            }
        }
        Ok(())
    }
}

/// The answer to an act the actor may not do.
pub(crate) fn not_permitted() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::UserManagementForbidden,
        "this account is not yours to administer this way",
    )
}

#[cfg(test)]
mod tests;
