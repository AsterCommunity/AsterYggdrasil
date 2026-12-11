//! `account_purge` enqueue: the deletion of an account (step 1) queues the purge of its content
//! (step 2) in its own transaction, so a committed deletion always has its purge task and a
//! rolled-back one never does. The caller wakes the dispatcher after the commit.

use aster_forge_db::transaction::InTransaction;

use super::create::{TypedTaskCreate, insert_typed_task_record};
use super::types::AccountPurgeTaskPayload;
use crate::config::RuntimeConfig;
use crate::errors::Result;

/// Queues the purge of the deleted account `account_id` in `txn`.
///
/// # Errors
///
/// The database error of the insert; return it from the transaction so the deletion rolls back.
pub(crate) async fn enqueue_account_purge_in(
    runtime_config: &RuntimeConfig,
    txn: &impl InTransaction,
    account_id: i64,
) -> Result<()> {
    let task = insert_typed_task_record(
        runtime_config,
        txn,
        TypedTaskCreate::<super::spec::AccountPurgeTask>::new(
            format!("account purge #{account_id}"),
            AccountPurgeTaskPayload { account_id },
        ),
    )
    .await?;
    tracing::debug!(task_id = task.id, account_id, "account purge task queued");
    Ok(())
}
