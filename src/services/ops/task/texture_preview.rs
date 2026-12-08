//! `texture_preview_generate` enqueue contract.
//!
//! Request traffic for a missing preview asks for its generation task through
//! Forge's [`aster_forge_tasks::ensure_active_task`], which owns the state
//! dispatch: a pending, processing or retrying task is reused, a terminal
//! failure is reported instead of re-enqueued, and a succeeded or canceled
//! task is rebuilt so a preview whose stored object was removed regenerates.
//! The product supplies the target identity (kind plus display name), the
//! lookup, the insert and the dispatcher wakeup.
//!
//! Preview tasks carry no dedupe key. The unique index has no state
//! predicate, so a terminal task would hold its key forever and block
//! regeneration after cache removal. Two concurrent first requests may
//! therefore both enqueue; both tasks render the same immutable storage key,
//! so the loser is one redundant render, not a divergence.

use crate::db::repository::background_task_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{RuntimeConfigRuntimeState, TaskRuntimeState};
use aster_forge_tasks::{EnsuredTask, TaskEnqueueOutcome};
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::task::BackgroundTaskKind;

use super::create::{TypedTaskCreate, insert_typed_task_record};
use super::types::TexturePreviewGenerateTaskPayload;

/// Request-path view of the generation task for one preview target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TexturePreviewTaskState {
    /// A task is queued or executing (possibly just enqueued by this call).
    Pending,
    /// The latest task failed terminally; the endpoint reports the preview as
    /// unavailable instead of letting clients retry forever.
    Failed,
}

/// Idempotently ensures a preview generation task for the hash+model target.
///
/// # Errors
///
/// A database error from the lookup or the insert, and an internal error for
/// [`EnsuredTask::DedupeKeyHeld`], which preview tasks cannot produce because
/// they carry no dedupe key (see [`preview_task_state`]).
pub(crate) async fn ensure_texture_preview_task<S>(
    state: &S,
    payload: &TexturePreviewGenerateTaskPayload,
    file_name: &str,
) -> Result<TexturePreviewTaskState>
where
    S: TaskRuntimeState + RuntimeConfigRuntimeState,
{
    let display_name = preview_task_display_name(payload, file_name);
    let ensured = aster_forge_tasks::ensure_active_task(
        || find_latest_preview_task(state, &display_name),
        || enqueue_preview_task(state, &display_name, payload),
        || state.wake_background_task_dispatcher(),
    )
    .await?;
    preview_task_state(ensured)
}

/// The task's display name, which identifies its target: the hash plus the
/// spec-derived file name. Without the file name, a failed task under an old
/// render spec would permanently block enqueueing a new variant of the same
/// texture after the spec changes.
fn preview_task_display_name(
    payload: &TexturePreviewGenerateTaskPayload,
    file_name: &str,
) -> String {
    format!("texture preview {} ({})", payload.texture_hash, file_name)
}

/// The newest preview task for the target, read from the writer so a task
/// this instance just inserted is visible.
async fn find_latest_preview_task<S: TaskRuntimeState>(
    state: &S,
    display_name: &str,
) -> Result<Option<background_task::Model>> {
    background_task_repo::find_latest_by_kind_and_display_name(
        state.writer_db(),
        BackgroundTaskKind::TexturePreviewGenerate,
        display_name,
    )
    .await
}

/// Inserts a fresh preview task. Without a dedupe key the insert never
/// collides, so it always reports [`TaskEnqueueOutcome::Inserted`].
async fn enqueue_preview_task<S>(
    state: &S,
    display_name: &str,
    payload: &TexturePreviewGenerateTaskPayload,
) -> Result<TaskEnqueueOutcome<background_task::Model>>
where
    S: TaskRuntimeState + RuntimeConfigRuntimeState,
{
    insert_typed_task_record(
        state,
        state.writer_db(),
        TypedTaskCreate::<super::spec::TexturePreviewGenerateTask>::new(
            display_name,
            crate::runtime::clock::unlocked_write_time(state.clock())?,
            payload.clone(),
        ),
    )
    .await
    .map(TaskEnqueueOutcome::Inserted)
}

/// Maps Forge's outcome onto what the preview endpoint answers.
///
/// `DedupeKeyHeld` needs an insert that reports a dedupe collision, which
/// [`enqueue_preview_task`] never does. Should a future change add a key
/// without releasing it on terminal states, the request fails with an internal
/// error instead of answering 202 for a task that will never run.
fn preview_task_state(
    ensured: EnsuredTask<background_task::Model>,
) -> Result<TexturePreviewTaskState> {
    match ensured {
        EnsuredTask::Enqueued(_) | EnsuredTask::AlreadyActive(_) => {
            Ok(TexturePreviewTaskState::Pending)
        }
        EnsuredTask::PreviouslyFailed(task) => {
            tracing::debug!(
                task_id = task.id,
                error = task.last_error.as_deref().unwrap_or("unknown"),
                "texture preview task previously failed; refusing to re-enqueue"
            );
            Ok(TexturePreviewTaskState::Failed)
        }
        EnsuredTask::DedupeKeyHeld(task) => Err(AsterError::internal_error(format!(
            "texture preview task {} holds a dedupe key; preview tasks must not carry one",
            task.id
        ))),
    }
}

#[cfg(test)]
mod tests;
