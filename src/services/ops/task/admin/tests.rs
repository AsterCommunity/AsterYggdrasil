#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;
use sea_orm::{ConnectionTrait, Statement};

use super::*;
use crate::runtime::AppState;
use crate::services::ops::task::test_support::{STEVE_HASH, run_due, tasks};
use crate::services::ops::task::texture_preview::ensure_texture_preview_task;
use crate::services::ops::task::types::TexturePreviewGenerateTaskPayload;

async fn state() -> AppState {
    let root = std::env::temp_dir().join(format!("ygg-admin-task-{}", uuid::Uuid::new_v4()));
    let mut config = crate::config::Config::default();
    config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
    config.server.temp_dir = root.join("tmp").to_string_lossy().into_owned();
    crate::runtime::test_support::setup_state_with_config(
        crate::runtime::test_support::connect_in_memory().await,
        std::sync::Arc::new(config),
    )
    .await
}

/// Queues a preview of the builtin Steve skin: a default-model one renders, a slim one fails
/// for good when it runs.
async fn queue(state: &AppState, model: MinecraftTextureModel, file_name: &str) {
    ensure_texture_preview_task(
        state,
        &TexturePreviewGenerateTaskPayload {
            texture_hash: STEVE_HASH.to_owned(),
            texture_model: model,
        },
        file_name,
    )
    .await
    .unwrap();
}

/// Writes one column of task `id` directly, as a legacy import or an operator's repair would.
async fn set_column(state: &AppState, id: i64, assignment: &str) {
    state
        .writer_db()
        .execute_raw(Statement::from_string(
            state.writer_db().get_database_backend(),
            format!("UPDATE aster_forge_tasks SET {assignment} WHERE id = {id}"),
        ))
        .await
        .unwrap();
}

fn task_ids(page: &CursorPage<AdminTaskEntry, IdCursor>) -> Vec<i64> {
    page.items
        .iter()
        .map(|entry| match entry {
            AdminTaskEntry::Task(task) => task.id,
            AdminTaskEntry::Undecodable { id } => *id,
        })
        .collect()
}

/// Newest first, filtered by status and kind, paged by id; a row of a kind Yggdrasil does not
/// run stays listed in its place as undecodable.
#[tokio::test]
async fn the_list_pages_filters_and_keeps_undecodable_rows() {
    let state = state().await;
    queue(&state, MinecraftTextureModel::Slim, "a.png").await;
    assert_eq!(run_due(&state).await, 1);
    queue(&state, MinecraftTextureModel::Default, "b.png").await;
    queue(&state, MinecraftTextureModel::Default, "c.png").await;
    let ids: Vec<i64> = tasks(&state).await.iter().map(TaskView::id).collect();

    let all = AdminTaskListFilters::default();
    let first = list_tasks_paginated_for_admin(&state, PageLimit::new(2, 100), all, None)
        .await
        .unwrap();
    assert_eq!(task_ids(&first), ids[..2]);
    assert_eq!(first.total, 3);
    let rest =
        list_tasks_paginated_for_admin(&state, PageLimit::new(2, 100), all, first.next_cursor)
            .await
            .unwrap();
    assert_eq!(task_ids(&rest), ids[2..]);

    let failed = AdminTaskListFilters {
        status: Some(BackgroundTaskStatus::Failed),
        kind: Some(BackgroundTaskKind::TexturePreviewGenerate),
    };
    let page = list_tasks_paginated_for_admin(&state, PageLimit::new(20, 100), failed, None)
        .await
        .unwrap();
    let [AdminTaskEntry::Task(task)] = page.items.as_slice() else {
        panic!("one failed task: {:?}", page.items);
    };
    assert_eq!(task.status, BackgroundTaskStatus::Failed);
    assert_eq!(task.attempt_count, 1);
    assert_eq!(task.max_attempts, 3);
    assert!(!task.can_retry, "a render failure is final");
    assert!(task.finished_at.is_some());
    assert!(task.last_error.is_some());

    set_column(&state, ids[1], "kind = 'retired_kind'").await;
    let page = list_tasks_paginated_for_admin(&state, PageLimit::new(20, 100), all, None)
        .await
        .unwrap();
    assert!(matches!(
        page.items[1],
        AdminTaskEntry::Undecodable { id } if id == ids[1]
    ));
}

/// A task's `user:<id>` subject is its creator.
#[tokio::test]
async fn a_user_subject_is_the_creator() {
    let state = state().await;
    queue(&state, MinecraftTextureModel::Default, "a.png").await;
    let id = tasks(&state).await[0].id();
    set_column(&state, id, "subject = 'user:7'").await;
    let page = list_tasks_paginated_for_admin(
        &state,
        PageLimit::new(20, 100),
        AdminTaskListFilters::default(),
        None,
    )
    .await
    .unwrap();
    let AdminTaskEntry::Task(task) = &page.items[0] else {
        panic!("the task decodes");
    };
    assert_eq!(task.creator_user_id, Some(7));
}

/// An operator's retry requeues a failure that allows one, and refuses the others.
#[tokio::test]
async fn retry_requeues_only_a_retryable_failure() {
    let state = state().await;
    let audit = audit::AuditContext::system();
    queue(&state, MinecraftTextureModel::Slim, "a.png").await;
    queue(&state, MinecraftTextureModel::Default, "b.png").await;
    assert_eq!(run_due(&state).await, 2);
    queue(&state, MinecraftTextureModel::Default, "c.png").await;
    let ids: Vec<i64> = tasks(&state).await.iter().map(TaskView::id).collect();
    let (pending, succeeded, failed) = (ids[0], ids[1], ids[2]);

    let refused = retry_task_for_admin_with_audit(&state, failed, &audit).await;
    assert!(
        matches!(refused, Err(AsterError::ValidationError(_))),
        "{refused:?}"
    );
    for not_failed in [pending, succeeded] {
        let refused = retry_task_for_admin_with_audit(&state, not_failed, &audit).await;
        assert!(
            matches!(refused, Err(AsterError::ValidationError(_))),
            "{refused:?}"
        );
    }
    let missing = retry_task_for_admin_with_audit(&state, failed + 100, &audit).await;
    assert!(
        matches!(missing, Err(AsterError::RecordNotFound(_))),
        "{missing:?}"
    );

    // An imported failure the old queue allowed a retry for.
    set_column(&state, failed, "failure_retry = 'manual'").await;
    let retried = retry_task_for_admin_with_audit(&state, failed, &audit)
        .await
        .unwrap();
    assert_eq!(retried.status, BackgroundTaskStatus::Pending);
    assert_eq!(retried.attempt_count, 0);
    assert!(!retried.can_retry);
    assert_eq!(run_due(&state).await, 2, "the requeued task runs again");
}

/// Cleanup deletes the finished tasks before its cutoff, by status, and refuses an active one.
#[tokio::test]
async fn cleanup_deletes_finished_tasks_before_the_cutoff() {
    let state = state().await;
    queue(&state, MinecraftTextureModel::Slim, "a.png").await;
    queue(&state, MinecraftTextureModel::Default, "b.png").await;
    assert_eq!(run_due(&state).await, 2);
    queue(&state, MinecraftTextureModel::Default, "c.png").await;
    let cutoff = crate::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read")
        + chrono::Duration::minutes(1);

    let refused = cleanup_tasks_for_admin(
        &state,
        AdminTaskCleanupFilters {
            finished_before: cutoff,
            kind: None,
            status: Some(BackgroundTaskStatus::Pending),
        },
    )
    .await;
    assert!(matches!(refused, Err(AsterError::ValidationError(_))));
    let past = cleanup_tasks_for_admin(
        &state,
        AdminTaskCleanupFilters {
            finished_before: crate::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read")
                - chrono::Duration::hours(1),
            kind: None,
            status: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(past, 0, "nothing finished an hour ago");

    let removed = cleanup_tasks_for_admin(
        &state,
        AdminTaskCleanupFilters {
            finished_before: cutoff,
            kind: Some(BackgroundTaskKind::TexturePreviewGenerate),
            status: Some(BackgroundTaskStatus::Failed),
        },
    )
    .await
    .unwrap();
    assert_eq!(removed, 1);
    let left: Vec<TaskStatus> = tasks(&state)
        .await
        .iter()
        .map(|task| task.lifecycle().phase.status())
        .collect();
    assert_eq!(left, [TaskStatus::Pending, TaskStatus::Succeeded]);
}

/// A queued task's cancellation is requested and a consumer finishes it canceled without
/// rendering; a finished task cannot be canceled; a repeated request answers the same task.
#[tokio::test]
async fn cancel_requests_a_queued_task_and_refuses_a_finished_one() {
    let state = state().await;
    let audit = audit::AuditContext::system();
    queue(&state, MinecraftTextureModel::Default, "a.png").await;
    assert_eq!(run_due(&state).await, 1);
    queue(&state, MinecraftTextureModel::Default, "b.png").await;
    let ids: Vec<i64> = tasks(&state).await.iter().map(TaskView::id).collect();
    let (queued, finished) = (ids[0], ids[1]);

    let requested = cancel_task_for_admin_with_audit(&state, queued, &audit)
        .await
        .unwrap();
    assert_eq!(requested.status, BackgroundTaskStatus::Canceling);
    let again = cancel_task_for_admin_with_audit(&state, queued, &audit)
        .await
        .unwrap();
    assert_eq!(again.status, BackgroundTaskStatus::Canceling);
    let refused = cancel_task_for_admin_with_audit(&state, finished, &audit).await;
    assert!(
        matches!(refused, Err(AsterError::ValidationError(_))),
        "{refused:?}"
    );
    let missing = cancel_task_for_admin_with_audit(&state, queued + 100, &audit).await;
    assert!(
        matches!(missing, Err(AsterError::RecordNotFound(_))),
        "{missing:?}"
    );

    assert_eq!(
        run_due(&state).await,
        1,
        "a consumer finishes the cancellation"
    );
    let canceled = state.task_queue().find(queued).await.unwrap().unwrap();
    assert_eq!(canceled.lifecycle().phase.status(), TaskStatus::Canceled);
    assert!(
        canceled.output::<TexturePreview>().unwrap().is_none(),
        "the handler did not run"
    );
}
