//! Background task DTOs and stored payload shapes.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use aster_forge_auth::flows::{AccountPurge, AccountPurgePayload, AccountPurged};
use aster_forge_tasks::{TaskKind, TaskKindName, TaskStatus};

use super::texture_preview::TexturePreview;
use crate::services::user::account_hooks::YggdrasilAccountHooks;

/// Forge's account purge task over Yggdrasil's hooks: the type whose kind name, payload and
/// output the admin API reads.
pub(crate) type AccountPurgeTask = AccountPurge<YggdrasilAccountHooks>;

/// The kinds Yggdrasil's task queue runs, by their stored wire names. A row of any other kind
/// is listed as undecodable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BackgroundTaskKind {
    /// Generates the preview image for an uploaded texture.
    TexturePreviewGenerate,
    /// Purges a deleted account's content, queued by Forge's account deletion.
    AccountPurge,
}

impl BackgroundTaskKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 2] = [Self::TexturePreviewGenerate, Self::AccountPurge];

    /// The kind's name in Forge's task table.
    pub const fn name(self) -> TaskKindName {
        match self {
            Self::TexturePreviewGenerate => TexturePreview::KIND,
            Self::AccountPurge => <AccountPurgeTask as TaskKind>::KIND,
        }
    }

    /// The kind stored as `wire`, if Yggdrasil runs it.
    pub fn from_wire(wire: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.name().as_str() == wire)
    }
}

/// A task's lifecycle status, as the admin API lists and filters it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BackgroundTaskStatus {
    /// Queued and waiting for a worker.
    Pending,
    /// Held by a worker under a processing lease.
    Processing,
    /// Its cancellation was requested; a worker finishes it.
    Canceling,
    /// Waiting for its next attempt after a retryable failure.
    Retry,
    /// Finished successfully.
    Succeeded,
    /// Finished with a permanent failure.
    Failed,
    /// Canceled before it completed.
    Canceled,
}

impl BackgroundTaskStatus {
    /// Whether the task has finished.
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Canceled)
    }
}

impl From<TaskStatus> for BackgroundTaskStatus {
    fn from(status: TaskStatus) -> Self {
        match status {
            TaskStatus::Pending => Self::Pending,
            TaskStatus::Processing => Self::Processing,
            TaskStatus::Canceling => Self::Canceling,
            TaskStatus::Retry => Self::Retry,
            TaskStatus::Succeeded => Self::Succeeded,
            TaskStatus::Failed => Self::Failed,
            TaskStatus::Canceled => Self::Canceled,
        }
    }
}

impl From<BackgroundTaskStatus> for TaskStatus {
    fn from(status: BackgroundTaskStatus) -> Self {
        match status {
            BackgroundTaskStatus::Pending => Self::Pending,
            BackgroundTaskStatus::Processing => Self::Processing,
            BackgroundTaskStatus::Canceling => Self::Canceling,
            BackgroundTaskStatus::Retry => Self::Retry,
            BackgroundTaskStatus::Succeeded => Self::Succeeded,
            BackgroundTaskStatus::Failed => Self::Failed,
            BackgroundTaskStatus::Canceled => Self::Canceled,
        }
    }
}

/// Stable presentation codes the admin UI maps to localized strings; the
/// wire values must not drift once a frontend ships against them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TaskPresentationCode {
    /// Status line for a task that finished failed; params may carry the
    /// last error.
    StatusTextFailed,
    /// Status line for a task that ended quietly (canceled, nothing done).
    StatusTextQuiet,
    /// Status line for a task that finished successfully.
    StatusTextSucceeded,
    /// Title line for a texture preview generation task; params carry the
    /// texture hash being previewed.
    TexturePreviewGenerateHash,
    /// Title line for Forge's account purge task; params carry the deleted
    /// account's id.
    AccountPurge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Localizable display message for one task line: a presentation code plus
/// the parameters the client substitutes into the translated template.
pub struct TaskPresentationMessage {
    /// Presentation code the client maps to a translation key.
    pub code: TaskPresentationCode,
    /// Template parameters keyed by placeholder name; omitted when empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

/// Localized title/status lines for a task, so the admin UI can render
/// human-readable task entries without knowing task internals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct TaskPresentation {
    /// What the task is, for task kinds that have a stable title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<TaskPresentationMessage>,
    /// How the task ended or is doing, when the state has a display line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskPresentationMessage>,
}

/// The user who created a task, joined into admin task listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct TaskCreatorSummary {
    /// Creator's user ID; absent from the listing when the account is gone.
    pub id: i64,
    /// Creator's username at query time.
    pub username: String,
    /// Creator's email at query time.
    pub email: String,
}

/// Generation target for the `texture_preview_generate` task: the texture hash
/// plus the skin model it binds to. The preview spec (engine, size, quality)
/// is intentionally absent — the worker always renders with the runtime
/// config's current spec, so spec changes are picked up by the next task
/// without re-enqueueing by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct TexturePreviewGenerateTaskPayload {
    /// Hash of the texture the preview renders.
    pub texture_hash: String,
    /// Skin model the texture is bound to, which decides the render shape.
    pub texture_model: aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel,
}

/// Result stored by a finished texture preview generation task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct TexturePreviewGenerateTaskResult {
    /// Preview file name the task ensured in object storage; a task that found
    /// the preview already cached reports the existing name with
    /// `reused_existing = true`.
    pub file_name: String,
    /// True when an up-to-date preview was already in storage and no render
    /// work was done.
    pub reused_existing: bool,
}

/// Payload of Forge's account purge task: the deleted account it purges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct AccountPurgeTaskPayload {
    /// The deleted account's id.
    pub account_id: i64,
}

impl From<AccountPurgePayload> for AccountPurgeTaskPayload {
    fn from(payload: AccountPurgePayload) -> Self {
        Self {
            account_id: payload.account_id,
        }
    }
}

/// Result stored by a finished Forge account purge task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct AccountPurgeTaskResult {
    /// Batches the last attempt ran.
    pub batches: u32,
}

impl From<AccountPurged> for AccountPurgeTaskResult {
    fn from(purged: AccountPurged) -> Self {
        Self {
            batches: purged.batches,
        }
    }
}

/// A task's payload, tagged by its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskPayload {
    /// A texture preview generation task.
    TexturePreviewGenerate(TexturePreviewGenerateTaskPayload),
    /// Forge's account purge task.
    AccountPurge(AccountPurgeTaskPayload),
}

/// A finished task's result; variants mirror [`TaskPayload`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskResult {
    /// Result of a texture preview generation task.
    TexturePreviewGenerate(TexturePreviewGenerateTaskResult),
    /// Result of Forge's account purge task.
    AccountPurge(AccountPurgeTaskResult),
}

/// One entry of the admin task list, in its place in id order.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[serde(tag = "entry", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "`Task(TaskInfo)` is about 400 bytes against `Undecodable`'s 8, and it can't shrink \
              below the lint's limit: the list is the panel's only task read (no detail endpoint), \
              its rows and detail dialog render the strings, steps, presentation and times that \
              make up most of it, and a page is serialized once and dropped"
)]
pub enum AdminTaskEntry {
    /// A task, read.
    Task(TaskInfo),
    /// A task whose row does not decode (an unknown kind, or a value no Forge version writes):
    /// listed by id so an operator sees it instead of losing it.
    Undecodable {
        /// The task's id.
        id: i64,
    },
}

/// One background task as served to the admin task management API: the task
/// record plus its lifecycle, progress, and localized presentation.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct TaskInfo {
    /// Task id.
    pub id: i64,
    /// The task's kind.
    pub kind: BackgroundTaskKind,
    /// Current lifecycle status.
    pub status: BackgroundTaskStatus,
    /// Human-readable task name for listings.
    pub display_name: String,
    /// ID of the user the task belongs to (its `user:<id>` subject); `None` for system tasks.
    pub creator_user_id: Option<i64>,
    /// Creator account summary, joined when the account still exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator: Option<TaskCreatorSummary>,
    /// Units of work completed so far.
    pub progress_current: i64,
    /// Total units of work the task expects to process.
    pub progress_total: i64,
    /// Progress as 0-100 percent, derived from current/total.
    pub progress_percent: i32,
    /// Plain-text status line, when the task reported one.
    pub status_text: Option<String>,
    /// Attempts that counted so far.
    pub attempt_count: u32,
    /// Attempts allowed before the task gives up and stays failed.
    pub max_attempts: u32,
    /// Error message from the most recent failed attempt.
    pub last_error: Option<String>,
    /// Typed payload describing the work.
    pub payload: TaskPayload,
    /// Typed result, present once the task succeeded.
    pub result: Option<TaskResult>,
    /// Per-step execution trace recorded while the task ran.
    pub steps: Vec<aster_forge_tasks::TaskStepInfo>,
    /// Whether an admin may retry this task from its current state.
    pub can_retry: bool,
    /// Localized title/status lines for admin UI display.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presentation: Option<TaskPresentation>,
    /// When the current lease lapses, while a worker holds the task.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub lease_expires_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When a worker first started the task (UTC), if one did.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub started_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When the task finished (UTC), once it did.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub finished_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When the task was queued (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the task last changed (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}
