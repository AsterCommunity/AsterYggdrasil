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

use super::update::{administration_refused, sign_in_again};
use super::{DeleteAdminUserOutput, get_user};
use crate::errors::{AsterError, Result};
use crate::runtime::{SharedRuntimeState, TaskQueueRuntimeState};
use crate::services::ops::audit::AuditRequestInfo;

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
        async |auth| -> Result<bool> {
            let held = match accounts
                .lock_for_admin(auth, &actor, AccountId::new(id), Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found(format!("user #{id}")));
                }
            };
            Ok(
                match flows
                    .delete_account_in(held, NameAfterDeletion::Release, info)
                    .await?
                {
                    AccountDeletion::Deleted(_) => false,
                    AccountDeletion::Refused => true,
                },
            )
        },
    )
    .await?;
    if refused {
        return Err(administration_refused());
    }
    // The purge was queued with the deletion: wake the consumers instead of waiting for a poll.
    state.task_queue().wake();
    tracing::debug!(user_id = id, "admin user deleted; purge queued");
    Ok(DeleteAdminUserOutput { user })
}
