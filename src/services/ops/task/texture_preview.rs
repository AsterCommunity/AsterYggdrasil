//! The `texture_preview_generate` task: renders a cached skin preview in a worker process, so
//! the preview endpoint never renders inline, and the request path's ensure contract.

use std::num::NonZeroU32;

use aster_forge_tasks::{
    EnsuredTask, NewTask, TaskContext, TaskFailure, TaskHandler, TaskKind, TaskKindName,
    TaskLaneName, TaskRetryClass, TaskRun,
};

use super::FALLBACK;
use super::types::{TexturePreviewGenerateTaskPayload, TexturePreviewGenerateTaskResult};
use crate::errors::{AsterError, Result};
use crate::runtime::{AppState, TaskQueueRuntimeState};

/// The `texture_preview_generate` kind and its handler. The wire name is the one the
/// pre-adoption task table stored, so imported tasks run unchanged (their payload's extra
/// `kind` tag is ignored when it decodes).
#[derive(Clone)]
pub struct TexturePreview {
    state: AppState,
}

impl TexturePreview {
    /// The handler, rendering with `state`'s storage and runtime configuration.
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

impl TaskKind for TexturePreview {
    const KIND: TaskKindName = TaskKindName::new("texture_preview_generate");
    type Payload = TexturePreviewGenerateTaskPayload;
    type Output = TexturePreviewGenerateTaskResult;
}

impl TaskHandler for TexturePreview {
    const LANE: TaskLaneName = FALLBACK;
    /// A render failure that is not transient (a corrupt source, an invalid PNG) fails again, so
    /// three attempts cover a storage or database outage without burning work on the rest.
    const MAX_ATTEMPTS: NonZeroU32 = match NonZeroU32::new(3) {
        Some(attempts) => attempts,
        None => NonZeroU32::MIN,
    };
    type Error = AsterError;

    async fn run(
        &self,
        task: TaskRun<'_, Self::Payload>,
        ctx: &TaskContext,
    ) -> Result<Self::Output> {
        let task_id = task.task().id();
        let task_kind = task.task().kind();
        let attempt = task.task().attempt_count();
        tracing::debug!(task_id, task_kind, attempt, "background task started");
        let started = std::time::Instant::now();
        if let Err(error) = ctx.ensure_active() {
            tracing::debug!(
                task_id,
                task_kind,
                attempt,
                outcome = "interrupted",
                "background task stopped"
            );
            return Err(error.into());
        }
        let outcome =
            match crate::services::texture::generate_preview_object(&self.state, task.payload())
                .await
            {
                Ok(outcome) => outcome,
                Err(error) => {
                    tracing::debug!(
                        task_id,
                        task_kind,
                        attempt,
                        error_code = error.code(),
                        reason = retry_class(&error).as_str(),
                        "background task attempt failed"
                    );
                    return Err(error);
                }
            };
        tracing::debug!(
            task_id,
            task_kind,
            attempt,
            reused_existing = outcome.reused_existing,
            duration_ms =
                aster_forge_utils::numbers::duration_to_u64_millis_saturating(started.elapsed()),
            "background task completed"
        );
        Ok(TexturePreviewGenerateTaskResult {
            file_name: outcome.file_name,
            reused_existing: outcome.reused_existing,
        })
    }

    fn failure(&self, error: &AsterError) -> TaskFailure {
        let class = retry_class(error);
        tracing::debug!(
            task_kind = Self::KIND.as_str(),
            retry_class = retry_class(error).as_str(),
            error_code = error.code(),
            error = %error,
            "background task failure classified"
        );
        TaskFailure::new(class, error.code(), error)
    }
}

/// A database or storage outage may pass, so it retries; storage IO surfaces as
/// `InternalError`. Anything else (a render failure, mapped to a validation error, or a texture
/// that is gone) fails again and does not retry.
fn retry_class(error: &AsterError) -> TaskRetryClass {
    match error {
        AsterError::DatabaseConnection(_)
        | AsterError::DatabaseOperation(_)
        | AsterError::DatabaseOperationClassified { .. }
        | AsterError::InternalError(_) => TaskRetryClass::Auto,
        AsterError::Public { .. }
        | AsterError::DatabaseCommitOutcomeUnknown { .. }
        | AsterError::ConfigError(_)
        | AsterError::ValidationError(_)
        | AsterError::AuthInvalidCredentials(_)
        | AsterError::AuthTokenInvalid(_)
        | AsterError::AuthTokenExpired(_)
        | AsterError::AuthForbidden(_)
        | AsterError::RecordNotFound(_)
        | AsterError::ExternalAuthError(_)
        | AsterError::MailNotConfigured(_)
        | AsterError::MailDeliveryFailed(_)
        | AsterError::TaskInterrupted(_) => TaskRetryClass::Never,
    }
}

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
            // The ensure below sets no dedupe key, so Forge never answers `DedupeKeyHeld` here.
            // Should that change, nothing was enqueued and nothing is running, so the honest
            // answer is "unavailable", never a 202 clients would poll forever.
            EnsuredTask::DedupeKeyHeld(_) => Self::Failed,
        }
    }
}

/// At most one live preview task per hash and render variant (`TaskQueue::ensure`): an active
/// task (pending, processing, canceling, retry) is kept; a failed one is not rebuilt (a failed
/// render is deterministic or needs an operator); after a success, a cancellation or none, a
/// new task is queued, so a preview whose cached object was removed regenerates on the next
/// request. Forge wakes the consumers when it queues one.
///
/// No dedupe key is used: a finished task would hold it until retention purges it and block
/// regeneration after cache removal. Two concurrent first requests may both enqueue; both tasks
/// render the same immutable storage key, so the loser is one redundant render.
pub(crate) async fn ensure_texture_preview_task<S>(
    state: &S,
    payload: &TexturePreviewGenerateTaskPayload,
    file_name: &str,
) -> Result<TexturePreviewTaskState>
where
    S: TaskQueueRuntimeState,
{
    // The target carries the full variant identity: hash plus the spec-derived file name, so a
    // failed task under an old render spec does not block a new variant of the same texture.
    let task = NewTask::<TexturePreview>::new(
        format!("texture preview {} ({file_name})", payload.texture_hash),
        payload.clone(),
    )
    .target(format!("{}/{file_name}", payload.texture_hash));
    let ensured = state.task_queue().ensure(task).await?;
    let phase = match &ensured {
        EnsuredTask::Enqueued(_) => "enqueue_committed",
        EnsuredTask::AlreadyActive(_)
        | EnsuredTask::PreviouslyFailed(_)
        | EnsuredTask::DedupeKeyHeld(_) => "existing_task",
    };
    tracing::debug!(
        task_id = ensured.task().id(),
        task_kind = TexturePreview::KIND.as_str(),
        outcome = ensured.as_str(),
        phase,
        "texture preview task ensured"
    );
    Ok(TexturePreviewTaskState::of(&ensured))
}

#[cfg(test)]
mod tests;
