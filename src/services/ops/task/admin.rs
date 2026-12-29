//! The admin task API over Forge's queue: listing, an operator's retry, and the cleanup of
//! finished tasks.

use std::collections::{HashMap, HashSet};

use aster_forge_api::{CursorPage, IdCursor, PageLimit};
use aster_forge_auth::AccountId;
use aster_forge_auth::accounts::{Account, AccountStore};
use aster_forge_tasks::{
    CancelOutcome, RetryOutcome, TaskEntry, TaskFailureRetry, TaskFilter, TaskHandler as _,
    TaskKindFilter, TaskSetAside, TaskStatus, TaskView,
};
use aster_forge_utils::numbers::i64_to_i32;
use chrono::Utc;
use sea_orm::DatabaseConnection;

use super::presentation::build_task_presentation;
use super::texture_preview::TexturePreview;
use super::types::{
    AccountPurgeTask, AdminTaskEntry, BackgroundTaskKind, BackgroundTaskStatus, TaskCreatorSummary,
    TaskInfo, TaskPayload, TaskResult,
};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    AccountRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, SharedRuntimeState,
    TaskQueueRuntimeState,
};
use crate::services::ops::audit;

/// The subject prefix of a task that belongs to a user (`user:7`).
const USER_SUBJECT: &str = "user:";

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AdminTaskListFilters {
    pub(crate) kind: Option<BackgroundTaskKind>,
    pub(crate) status: Option<BackgroundTaskStatus>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AdminTaskCleanupFilters {
    pub(crate) finished_before: chrono::DateTime<Utc>,
    pub(crate) kind: Option<BackgroundTaskKind>,
    pub(crate) status: Option<BackgroundTaskStatus>,
}

/// The queue's filter for an optional kind and status.
fn task_filter(kind: Option<BackgroundTaskKind>, statuses: &[TaskStatus]) -> TaskFilter<'_> {
    TaskFilter {
        kind: kind.map_or(TaskKindFilter::Any, |kind| {
            TaskKindFilter::Only(kind.name())
        }),
        statuses,
        subject: None,
    }
}

/// A page of tasks, newest first, after `cursor`; a row that does not decode stays in its place.
pub(crate) async fn list_tasks_paginated_for_admin(
    state: &(
         impl DatabaseRuntimeState
         + AccountRuntimeState
         + RuntimeConfigRuntimeState
         + TaskQueueRuntimeState
     ),
    limit: PageLimit,
    filters: AdminTaskListFilters,
    cursor: Option<IdCursor>,
) -> Result<CursorPage<AdminTaskEntry, IdCursor>> {
    let limit = limit.at_most(state.runtime_config().operations().task_list_max_limit);
    let statuses: Vec<TaskStatus> = filters.status.into_iter().map(TaskStatus::from).collect();
    let page = state
        .task_queue()
        .list(
            &task_filter(filters.kind, &statuses),
            limit,
            cursor.as_ref(),
        )
        .await?;
    let items = page
        .items
        .into_iter()
        .map(|entry| match entry {
            TaskEntry::Task(task) => task_entry(&task),
            TaskEntry::Undecodable(id) => AdminTaskEntry::Undecodable { id },
        })
        .collect();
    let items =
        hydrate_task_creators(state.reader_db(), state.accounts().accounts(), items).await?;
    tracing::debug!(
        returned = items.len(),
        total = page.total,
        "admin tasks listed"
    );
    Ok(CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Deletes the finished tasks matching `filters` that finished before its cutoff, returning how
/// many it deleted. A cutoff in the future keeps nothing finished; a filter naming a non-finished
/// status is refused with a validation error (`purge_finished_before`'s typed check).
pub(crate) async fn cleanup_tasks_for_admin(
    state: &(impl TaskQueueRuntimeState + DatabaseRuntimeState),
    filters: AdminTaskCleanupFilters,
) -> Result<u64> {
    let statuses: Vec<TaskStatus> = filters.status.into_iter().map(TaskStatus::from).collect();
    let removed = state
        .task_queue()
        .purge_finished_before(
            &task_filter(filters.kind, &statuses),
            filters.finished_before,
            u64::MAX,
        )
        .await?;
    tracing::debug!(removed, "admin finished tasks cleaned up");
    Ok(removed)
}

/// Queues the failed task `task_id` again and records the retry in the audit log.
pub(crate) async fn retry_task_for_admin_with_audit(
    state: &(impl SharedRuntimeState + TaskQueueRuntimeState),
    task_id: i64,
    audit_ctx: &audit::AuditContext,
) -> Result<TaskInfo> {
    let queue = state.task_queue();
    // Read before the transaction: on SQLite a pool read waits while a write transaction is open.
    let previous_attempt_count = queue
        .find(task_id)
        .await?
        .map_or(0, |task| task.lifecycle().attempts);
    let outcome = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<RetryOutcome> {
            let outcome = queue.retry_in(txn, task_id).await?;
            if let RetryOutcome::Requeued(task) = &outcome {
                tracing::debug!(
                    task_id = task.id(),
                    task_kind = task.kind(),
                    phase = "record_inserted",
                    "admin task retry recorded in transaction"
                );
            }
            Ok(outcome)
        },
    )
    .await?;
    let task = match outcome {
        RetryOutcome::Requeued(task) => {
            tracing::debug!(
                task_id = task.id(),
                task_kind = task.kind(),
                phase = "enqueue_committed",
                "admin task retry committed"
            );
            task
        }
        RetryOutcome::NotFailed(_) => {
            tracing::debug!(task_id, reason = "not_failed", "admin task retry rejected");
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TaskInvalidState,
                "only failed tasks can be retried",
            ));
        }
        RetryOutcome::NotRetryable(_) => {
            tracing::debug!(
                task_id,
                reason = "not_retryable",
                "admin task retry rejected"
            );
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TaskRetryNotAllowed,
                "this task failure cannot be retried",
            ));
        }
        RetryOutcome::NotFound => {
            tracing::debug!(task_id, reason = "not_found", "admin task retry rejected");
            return Err(AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TaskNotFound,
                "task",
            ));
        }
    };
    queue.wake();
    tracing::debug!(
        task_id = task.id(),
        task_kind = task.kind(),
        phase = "wake_signaled",
        "admin task retry wake signalled"
    );
    let info = admin_task_info(state, &task).await?;
    audit::log_with_details(
        state,
        audit_ctx,
        audit::AuditAction::TaskRetry,
        audit::AuditEntityType::Task,
        Some(info.id),
        Some(&info.display_name),
        || {
            audit::details(audit::TaskRetryAuditDetails {
                kind: task.kind().to_owned(),
                previous_attempt_count,
            })
        },
    )
    .await;
    Ok(info)
}

/// Requests the cancellation of the queued or running task `task_id` and records it in the
/// audit log: a worker, or the next consumer to claim it, finishes it as canceled.
pub(crate) async fn cancel_task_for_admin_with_audit(
    state: &(impl SharedRuntimeState + TaskQueueRuntimeState),
    task_id: i64,
    audit_ctx: &audit::AuditContext,
) -> Result<TaskInfo> {
    let queue = state.task_queue();
    let outcome = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<CancelOutcome> {
            let outcome = queue.cancel_in(txn, task_id).await?;
            if let CancelOutcome::Requested(task) = &outcome {
                tracing::debug!(
                    task_id = task.id(),
                    task_kind = task.kind(),
                    phase = "record_inserted",
                    "admin task cancellation recorded in transaction"
                );
            }
            Ok(outcome)
        },
    )
    .await?;
    let task = match outcome {
        CancelOutcome::Requested(task) => {
            tracing::debug!(
                task_id = task.id(),
                task_kind = task.kind(),
                phase = "enqueue_committed",
                "admin task cancellation committed"
            );
            task
        }
        // A repeated request changes nothing and is not audited again.
        CancelOutcome::AlreadyRequested(task) => {
            tracing::debug!(
                task_id = task.id(),
                outcome = "already_requested",
                "admin task cancel skipped"
            );
            return admin_task_info(state, &task).await;
        }
        CancelOutcome::Finished(_) => {
            tracing::debug!(task_id, reason = "finished", "admin task cancel rejected");
            return Err(AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::TaskInvalidState,
                "only queued or running tasks can be canceled",
            ));
        }
        CancelOutcome::NotFound => {
            tracing::debug!(task_id, reason = "not_found", "admin task cancel rejected");
            return Err(AsterError::record_not_found_code(
                crate::api::error_code::AsterErrorCode::TaskNotFound,
                "task",
            ));
        }
    };
    queue.wake();
    tracing::debug!(
        task_id = task.id(),
        task_kind = task.kind(),
        phase = "wake_signaled",
        "admin task cancel wake signalled"
    );
    let info = admin_task_info(state, &task).await?;
    audit::log(
        state,
        audit_ctx,
        audit::AuditAction::TaskCancel,
        audit::AuditEntityType::Task,
        Some(info.id),
        Some(&info.display_name),
        None,
    )
    .await;
    Ok(info)
}

/// `task` as the admin API shows it, with its creator; a task that does not decode is an
/// internal error here, since the queue just wrote it.
async fn admin_task_info(
    state: &(impl DatabaseRuntimeState + AccountRuntimeState),
    task: &TaskView,
) -> Result<TaskInfo> {
    match task_entry(task) {
        AdminTaskEntry::Task(info) => {
            with_creator(state.reader_db(), state.accounts().accounts(), info).await
        }
        AdminTaskEntry::Undecodable { id } => Err(AsterError::internal_error(format!(
            "task #{id} does not decode"
        ))),
    }
}

/// The admin entry of `task`: its info, or undecodable when its kind is not one Yggdrasil runs
/// or its stored values do not decode as that kind's.
fn task_entry(task: &TaskView) -> AdminTaskEntry {
    let undecodable = || AdminTaskEntry::Undecodable { id: task.id() };
    let Some(kind) = BackgroundTaskKind::from_wire(task.kind()) else {
        return undecodable();
    };
    let decoded = match kind {
        BackgroundTaskKind::TexturePreviewGenerate => task
            .payload::<TexturePreview>()
            .and_then(|payload| Ok((payload, task.output::<TexturePreview>()?)))
            .map(|(payload, output)| {
                (
                    payload.map(TaskPayload::TexturePreviewGenerate),
                    output.map(TaskResult::TexturePreviewGenerate),
                    TexturePreview::MAX_ATTEMPTS.get(),
                )
            }),
        BackgroundTaskKind::AccountPurge => task
            .payload::<AccountPurgeTask>()
            .and_then(|payload| Ok((payload, task.output::<AccountPurgeTask>()?)))
            .map(|(payload, output)| {
                (
                    payload.map(|payload| TaskPayload::AccountPurge(payload.into())),
                    output.map(|output| TaskResult::AccountPurge(output.into())),
                    AccountPurgeTask::MAX_ATTEMPTS.get(),
                )
            }),
    };
    let (Ok((Some(payload), result, max_attempts)), Ok(steps)) = (decoded, task.steps()) else {
        return undecodable();
    };
    let lifecycle = task.lifecycle();
    let status = BackgroundTaskStatus::from(task.status());
    let (progress_current, progress_total) = task.progress();
    let last_error = task.error().map(|(_, message)| message.to_owned());
    AdminTaskEntry::Task(TaskInfo {
        id: task.id(),
        kind,
        status,
        display_name: task.display_name().to_owned(),
        creator_user_id: task
            .subject()
            .and_then(|subject| subject.strip_prefix(USER_SUBJECT))
            .and_then(|id| id.parse().ok()),
        creator: None,
        progress_current,
        progress_total,
        progress_percent: progress_percent(status, progress_current, progress_total),
        status_text: task.status_text().map(str::to_owned),
        attempt_count: task.attempt_count(),
        max_attempts,
        presentation: Some(build_task_presentation(
            &payload,
            status,
            last_error.as_deref(),
        )),
        last_error,
        payload,
        result,
        steps,
        // A failure an operator may retry, or a task set aside because its finish kept failing.
        can_retry: task.failure_retry() == Some(TaskFailureRetry::Manual)
            || lifecycle.set_aside == TaskSetAside::ForFinish,
        lease_expires_at: task.lease_expires_at(),
        started_at: task.started_at(),
        finished_at: lifecycle.phase.finished_at(),
        created_at: task.created_at(),
        updated_at: task.updated_at(),
    })
}

fn progress_percent(status: BackgroundTaskStatus, current: i64, total: i64) -> i32 {
    if total <= 0 {
        return if status == BackgroundTaskStatus::Succeeded {
            100
        } else {
            0
        };
    }
    let percent = current.saturating_mul(100).checked_div(total).unwrap_or(0);
    i64_to_i32(percent.clamp(0, 100), "task progress percent").unwrap_or(0)
}

async fn with_creator(
    db: &DatabaseConnection,
    accounts: &AccountStore,
    mut info: TaskInfo,
) -> Result<TaskInfo> {
    if let Some(user_id) = info.creator_user_id {
        info.creator = accounts
            .find_in(db, AccountId::new(user_id))
            .await?
            .map(|account| TaskCreatorSummary::from(&account));
    }
    Ok(info)
}

async fn hydrate_task_creators(
    db: &DatabaseConnection,
    accounts: &AccountStore,
    entries: Vec<AdminTaskEntry>,
) -> Result<Vec<AdminTaskEntry>> {
    let creator_ids = entries
        .iter()
        .filter_map(|entry| match entry {
            AdminTaskEntry::Task(task) => task.creator_user_id,
            AdminTaskEntry::Undecodable { .. } => None,
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .map(AccountId::new)
        .collect::<Vec<_>>();
    if creator_ids.is_empty() {
        return Ok(entries);
    }
    let creators = accounts
        .find_many_in(db, &creator_ids)
        .await?
        .items
        .iter()
        .map(|account| (account.id().get(), TaskCreatorSummary::from(account)))
        .collect::<HashMap<_, _>>();
    Ok(entries
        .into_iter()
        .map(|entry| match entry {
            AdminTaskEntry::Task(mut task) => {
                task.creator = task
                    .creator_user_id
                    .and_then(|user_id| creators.get(&user_id).cloned());
                AdminTaskEntry::Task(task)
            }
            undecodable @ AdminTaskEntry::Undecodable { .. } => undecodable,
        })
        .collect())
}

impl From<&Account> for TaskCreatorSummary {
    fn from(account: &Account) -> Self {
        Self {
            id: account.id().get(),
            username: account.username().to_owned(),
            email: account.email().to_owned(),
        }
    }
}

#[cfg(test)]
mod tests;
