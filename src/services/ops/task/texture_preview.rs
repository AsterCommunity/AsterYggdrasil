//! `texture_preview_generate` enqueue contract.
//!
//! Request paths ask for a preview repeatedly while it is missing; Forge's
//! [`ensure_active_task`] keeps at most one live generation task per target,
//! and the request path learns whether to answer 202 or 404.

use aster_forge_tasks::{EnsuredTask, TaskEnqueueOutcome, ensure_active_task};
use aster_yggdrasil_model::types::task::BackgroundTaskKind;

use crate::db::repository::background_task_repo;
use crate::errors::Result;
use crate::runtime::{RuntimeConfigRuntimeState, TaskRuntimeState};

use super::create::{TypedTaskCreate, insert_typed_task_record};
use super::types::TexturePreviewGenerateTaskPayload;

/// Request-path view of the generation task for one preview target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TexturePreviewTaskState {
    /// A task is queued or executing (possibly just enqueued by this call).
    Pending,
    /// No task will produce the preview: the latest one failed terminally, so
    /// the endpoint reports the preview as unavailable instead of letting
    /// clients retry forever.
    Failed,
}

impl TexturePreviewTaskState {
    fn of<T>(ensured: &EnsuredTask<T>) -> Self {
        match ensured {
            EnsuredTask::Enqueued(_) | EnsuredTask::AlreadyActive(_) => Self::Pending,
            EnsuredTask::PreviouslyFailed(_) => Self::Failed,
            // The enqueue below sets no dedupe key and only reports
            // `Inserted`, so Forge never answers `DedupeKeyHeld` here. Should
            // that change, nothing was enqueued and nothing is running, so the
            // honest answer is "unavailable", never a 202 clients would poll
            // forever.
            EnsuredTask::DedupeKeyHeld(_) => Self::Failed,
        }
    }
}

/// Idempotently ensures a preview generation task for the hash+model target,
/// following [`ensure_active_task`]'s state contract: an active task (pending,
/// processing, retry) is kept and the dispatcher woken; a failed one is not
/// rebuilt (a failed render is deterministic or needs an operator); a
/// succeeded or canceled one, or none, gets a fresh task, so a preview whose
/// cached object was removed regenerates on the next request.
///
/// No dedupe key is used: the unique index has no state predicate, so a
/// terminal task would hold the key forever and block regeneration after
/// cache removal. Concurrent first requests may therefore both enqueue; both
/// tasks render the same immutable storage key, so the loser is one redundant
/// render, not a divergence.
pub(crate) async fn ensure_texture_preview_task<S>(
    state: &S,
    payload: &TexturePreviewGenerateTaskPayload,
    file_name: &str,
) -> Result<TexturePreviewTaskState>
where
    S: TaskRuntimeState + RuntimeConfigRuntimeState,
{
    // The display name carries the full variant identity: hash plus the
    // spec-derived file name. Without the file name, a failed task under an
    // old render spec would permanently block enqueueing a new variant of the
    // same texture after the spec changes.
    let display_name = format!("texture preview {} ({})", payload.texture_hash, file_name);
    let ensured = ensure_active_task(
        || {
            background_task_repo::find_latest_by_kind_and_display_name(
                state.writer_db(),
                BackgroundTaskKind::TexturePreviewGenerate,
                &display_name,
            )
        },
        || async {
            insert_typed_task_record(
                state.runtime_config(),
                state.writer_db(),
                TypedTaskCreate::<super::spec::TexturePreviewGenerateTask>::new(
                    display_name.clone(),
                    payload.clone(),
                ),
            )
            .await
            .map(TaskEnqueueOutcome::Inserted)
        },
        || state.wake_background_task_dispatcher(),
    )
    .await?;
    let task_state = TexturePreviewTaskState::of(&ensured);
    tracing::debug!(
        task_id = ensured.task().id,
        hash = payload.texture_hash,
        outcome = ensured.as_str(),
        "texture preview task ensured"
    );
    Ok(task_state)
}

#[cfg(test)]
mod tests;
