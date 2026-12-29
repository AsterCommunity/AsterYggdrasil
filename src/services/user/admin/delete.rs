//! Deleting an account, in Forge's two steps.
//!
//! 1. [`delete_user`]: the administrator's request, through `AccountFlows::delete_account_in`.
//!    Under the locks, the last-administrator rule decides (`may_administer_in` with
//!    `AdminRequest::Delete`); then Forge ends the account's sessions (launcher sessions
//!    included), links and allowances, the product's hooks remove its passkeys and linked
//!    sign-ins, the row is marked deleted and Forge queues its account purge in the same
//!    transaction. Its name is free from the commit on.
//! 2. Forge's account purge (`AccountFlows::account_purge`, on the queue's maintenance lane),
//!    later: under the deleted account's lock it calls `purge_deleted_in`
//!    (`services::user::account_hooks`), which removes the account's Minecraft profiles with
//!    their textures, its wardrobe and library assets, and last its profile row; stored objects
//!    go after a confirmed commit.

use aster_forge_auth::AccountId;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::lifecycle::NameAfterDeletion;
use aster_forge_auth::flows::AccountDeletion;
use aster_forge_auth::sessions::{Actor, AdminLock, Recency};
use aster_forge_db::transaction::with_transaction;

use super::update::{administration_refused, last_administrator, sign_in_again};
use super::{DeleteAdminUserOutput, get_user};
use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::{SharedRuntimeState, TaskQueueRuntimeState};
use crate::services::ops::audit::AuditRequestInfo;
use crate::services::user::admin_actor::{self, AdminAct};
use crate::services::user::admin_guard::{self, GuardVerdict, GuardedAction};

/// Deletes an account as `actor` (step 1). The last active administrator is refused (audited).
pub async fn delete_user<S>(
    state: &S,
    actor: Actor<'_>,
    id: i64,
    info: &AuditRequestInfo,
) -> Result<DeleteAdminUserOutput>
where
    S: SharedRuntimeState + TaskQueueRuntimeState,
{
    let user = get_user(state, id).await?;
    let kernel = state.accounts();
    let (accounts, flows) = (kernel.accounts(), kernel.flows());
    let refused = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Option<AsterError>> {
            let held = match accounts
                .lock_for_admin(auth, &actor, AccountId::new(id), Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found_code(
                        AsterErrorCode::UserNotFound,
                        format!("user #{id}"),
                    ));
                }
            };
            let txn = held.auth().transaction();
            let target = AccountId::new(id);
            let actor_may_manage = admin_actor::may(
                admin_actor::standing_in(&txn, admin_actor::admin_actor(&actor)).await?,
                AdminAct::Manage {
                    target: admin_actor::role_in(&txn, target).await?,
                },
            );
            let deleting_last_admin = actor_may_manage
                && admin_guard::verdict_in(&txn, accounts, target, GuardedAction::Delete).await?
                    == GuardVerdict::LastAdministrator;
            let refused = match flows
                .delete_account_in(held, NameAfterDeletion::Release, info)
                .await?
            {
                AccountDeletion::Deleted(_) => None,
                AccountDeletion::Refused if !actor_may_manage => Some(admin_actor::not_permitted()),
                AccountDeletion::Refused if deleting_last_admin => Some(last_administrator()),
                AccountDeletion::Refused => Some(administration_refused()),
            };
            Ok(refused)
        },
    )
    .await?;
    if let Some(error) = refused {
        tracing::debug!(
            user_id = id,
            reason = error.api_error_code().as_str(),
            "admin user delete rejected"
        );
        return Err(error);
    }
    // The purge was queued with the deletion: wake the consumers instead of waiting for a poll.
    tracing::debug!(
        user_id = id,
        phase = "enqueue_committed",
        "admin user deletion committed; purge queued"
    );
    state.task_queue().wake();
    tracing::debug!(
        user_id = id,
        phase = "wake_signaled",
        "admin user deletion purge wake signalled"
    );
    Ok(DeleteAdminUserOutput { user })
}
