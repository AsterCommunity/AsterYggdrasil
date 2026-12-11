use super::*;
use crate::runtime::AppState;
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::task::BackgroundTaskStatus;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;
use sea_orm::{ActiveModelTrait, EntityTrait, Set, Unchanged};

const FILE_NAME: &str = "skin-3d-default-fingerprint.png";

fn payload() -> TexturePreviewGenerateTaskPayload {
    TexturePreviewGenerateTaskPayload {
        texture_hash: "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133"
            .to_string(),
        texture_model: MinecraftTextureModel::Default,
    }
}

async fn tasks(state: &AppState) -> Vec<background_task::Model> {
    background_task::Entity::find()
        .all(state.writer_db())
        .await
        .expect("task query should succeed")
}

async fn set_status(state: &AppState, id: i64, status: BackgroundTaskStatus) {
    background_task::ActiveModel {
        id: Unchanged(id),
        status: Set(status),
        ..Default::default()
    }
    .update(state.writer_db())
    .await
    .expect("status update should succeed");
}

/// A state whose only task for the target is in `status`, with the wake of
/// that first enqueue already observed.
async fn state_with_latest(
    status: BackgroundTaskStatus,
) -> (AppState, aster_forge_tasks::WakeObserver, i64) {
    let state = crate::runtime::test_support::setup_state().await;
    let mut wakes = state.background_task_dispatch_wakeup().observe();
    assert_eq!(
        ensure_texture_preview_task(&state, &payload(), FILE_NAME)
            .await
            .expect("first ensure should enqueue"),
        TexturePreviewTaskState::Pending
    );
    assert!(wakes.take(), "an enqueue must wake the dispatcher");
    let first = tasks(&state).await;
    assert_eq!(first.len(), 1);
    set_status(&state, first[0].id, status).await;
    (state, wakes, first[0].id)
}

#[tokio::test]
async fn no_task_enqueues_one_pending_task_and_wakes() {
    let state = crate::runtime::test_support::setup_state().await;
    let mut wakes = state.background_task_dispatch_wakeup().observe();

    let answer = ensure_texture_preview_task(&state, &payload(), FILE_NAME)
        .await
        .expect("ensure should succeed");

    assert_eq!(answer, TexturePreviewTaskState::Pending);
    let rows = tasks(&state).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, BackgroundTaskStatus::Pending);
    assert_eq!(rows[0].kind, BackgroundTaskKind::TexturePreviewGenerate);
    assert!(wakes.take());
}

#[tokio::test]
async fn active_task_is_kept_and_the_dispatcher_woken() {
    for status in [
        BackgroundTaskStatus::Pending,
        BackgroundTaskStatus::Processing,
        BackgroundTaskStatus::Retry,
    ] {
        let (state, mut wakes, id) = state_with_latest(status).await;

        let answer = ensure_texture_preview_task(&state, &payload(), FILE_NAME)
            .await
            .expect("ensure should succeed");

        assert_eq!(answer, TexturePreviewTaskState::Pending, "{status:?}");
        let rows = tasks(&state).await;
        assert_eq!(rows.len(), 1, "{status:?}: no second task");
        assert_eq!(rows[0].id, id);
        assert!(
            wakes.take(),
            "{status:?}: an active task wakes the dispatcher"
        );
    }
}

#[tokio::test]
async fn failed_task_is_not_rebuilt_and_answers_failed() {
    let (state, mut wakes, id) = state_with_latest(BackgroundTaskStatus::Failed).await;

    let answer = ensure_texture_preview_task(&state, &payload(), FILE_NAME)
        .await
        .expect("ensure should not error on a failed task");

    assert_eq!(answer, TexturePreviewTaskState::Failed);
    let rows = tasks(&state).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert!(
        !wakes.take(),
        "a failed target must not wake the dispatcher"
    );
}

#[tokio::test]
async fn terminal_task_is_regenerated_when_asked_again() {
    for status in [
        BackgroundTaskStatus::Succeeded,
        BackgroundTaskStatus::Canceled,
    ] {
        let (state, mut wakes, id) = state_with_latest(status).await;

        let answer = ensure_texture_preview_task(&state, &payload(), FILE_NAME)
            .await
            .expect("regeneration ensure should succeed");

        assert_eq!(answer, TexturePreviewTaskState::Pending, "{status:?}");
        let rows = tasks(&state).await;
        assert_eq!(rows.len(), 2, "{status:?}: a terminal task must not block");
        let fresh = rows
            .iter()
            .find(|task| task.id != id)
            .expect("a fresh task exists");
        assert_eq!(fresh.status, BackgroundTaskStatus::Pending);
        assert!(
            wakes.take(),
            "{status:?}: the fresh task wakes the dispatcher"
        );
    }
}

#[tokio::test]
async fn concurrent_first_requests_both_answer_pending() {
    let state = crate::runtime::test_support::setup_state().await;
    let payload = payload();

    let (first, second) = tokio::join!(
        ensure_texture_preview_task(&state, &payload, FILE_NAME),
        ensure_texture_preview_task(&state, &payload, FILE_NAME),
    );

    assert_eq!(
        first.expect("first ensure"),
        TexturePreviewTaskState::Pending
    );
    assert_eq!(
        second.expect("second ensure"),
        TexturePreviewTaskState::Pending
    );
    // Without a dedupe key the race may enqueue one redundant task (both
    // render the same immutable object), never more, and never none.
    let rows = tasks(&state).await;
    assert!((1..=2).contains(&rows.len()), "got {} tasks", rows.len());
    assert!(
        rows.iter()
            .all(|task| task.status == BackgroundTaskStatus::Pending)
    );
}
