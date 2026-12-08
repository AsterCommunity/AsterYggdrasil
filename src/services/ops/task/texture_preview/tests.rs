use super::*;
use crate::runtime::AppState;
use aster_yggdrasil_model::types::task::BackgroundTaskStatus;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;
use sea_orm::{ActiveModelTrait, EntityTrait, QueryOrder, Set, Unchanged};

const FILE_NAME: &str = "skin-3d-default-fingerprint.png";

fn payload() -> TexturePreviewGenerateTaskPayload {
    TexturePreviewGenerateTaskPayload {
        texture_hash: "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133"
            .to_string(),
        texture_model: MinecraftTextureModel::Default,
    }
}

/// Every task row, oldest first.
async fn tasks(state: &AppState) -> Vec<background_task::Model> {
    background_task::Entity::find()
        .order_by_asc(background_task::Column::Id)
        .all(state.writer_db())
        .await
        .expect("task query should succeed")
}

async fn set_status(state: &AppState, id: i64, status: BackgroundTaskStatus) {
    let mut update = background_task::ActiveModel {
        id: Unchanged(id),
        ..Default::default()
    };
    update.status = Set(status);
    update
        .update(state.writer_db())
        .await
        .expect("task status update should succeed");
}

async fn ensure(state: &AppState) -> TexturePreviewTaskState {
    ensure_texture_preview_task(state, &payload(), FILE_NAME)
        .await
        .expect("ensure should succeed")
}

#[tokio::test]
async fn first_request_enqueues_one_pending_task_for_the_variant() {
    let state = crate::runtime::test_support::setup_state().await;
    let mut wakes = state.background_task_dispatch_wakeup().observe();

    assert_eq!(ensure(&state).await, TexturePreviewTaskState::Pending);

    assert!(wakes.take(), "an enqueued task wakes the dispatcher");
    let tasks = tasks(&state).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, BackgroundTaskStatus::Pending);
    assert_eq!(tasks[0].kind, BackgroundTaskKind::TexturePreviewGenerate);
    assert_eq!(
        tasks[0].display_name,
        preview_task_display_name(&payload(), FILE_NAME)
    );
    assert_eq!(
        tasks[0].dedupe_key, None,
        "preview tasks carry no dedupe key"
    );
}

/// The latest task's status decides the outcome, as Forge's state contract
/// prescribes, through the product's own lookup, insert and status mapping:
/// an enqueued or still active task wakes the dispatcher, a failed one does not.
#[tokio::test]
async fn every_latest_status_follows_the_forge_state_contract() {
    use BackgroundTaskStatus::{Canceled, Failed, Pending, Processing, Retry, Succeeded};
    for status in [Pending, Processing, Retry, Failed, Succeeded, Canceled] {
        let state = crate::runtime::test_support::setup_state().await;
        ensure(&state).await;
        let first = tasks(&state).await.remove(0);
        set_status(&state, first.id, status).await;
        let mut wakes = state.background_task_dispatch_wakeup().observe();

        let outcome = ensure(&state).await;

        let (expected, rows, wakes_dispatcher) = match status {
            Pending | Processing | Retry => (TexturePreviewTaskState::Pending, 1, true),
            Failed => (TexturePreviewTaskState::Failed, 1, false),
            Succeeded | Canceled => (TexturePreviewTaskState::Pending, 2, true),
        };
        assert_eq!(outcome, expected, "{status:?}");
        assert_eq!(
            wakes.take(),
            wakes_dispatcher,
            "{status:?}: dispatcher wake"
        );
        let tasks = tasks(&state).await;
        assert_eq!(tasks.len(), rows, "{status:?}");
        assert_eq!(
            tasks[0].status, status,
            "{status:?}: the old row is untouched"
        );
        if rows == 2 {
            assert_eq!(
                tasks[1].status, Pending,
                "{status:?}: the rebuild is pending"
            );
            assert_eq!(tasks[1].display_name, first.display_name, "{status:?}");
        }
    }
}

#[tokio::test]
async fn outcomes_map_to_the_endpoint_state_and_a_held_key_is_an_error() {
    let state = crate::runtime::test_support::setup_state().await;
    ensure(&state).await;
    let task = tasks(&state).await.remove(0);

    assert_eq!(
        preview_task_state(EnsuredTask::Enqueued(task.clone())).unwrap(),
        TexturePreviewTaskState::Pending
    );
    assert_eq!(
        preview_task_state(EnsuredTask::AlreadyActive(task.clone())).unwrap(),
        TexturePreviewTaskState::Pending
    );
    assert_eq!(
        preview_task_state(EnsuredTask::PreviouslyFailed(task.clone())).unwrap(),
        TexturePreviewTaskState::Failed
    );
    let held = preview_task_state(EnsuredTask::DedupeKeyHeld(task))
        .expect_err("a held dedupe key must not answer 202 for a task that never runs");
    assert_eq!(held.code(), AsterError::internal_error("").code());
}

/// Two first requests both see no task before either inserts (forced with a
/// barrier inside the product's lookup): both enqueue, both answer Pending,
/// and later requests reuse the newest task instead of adding a third.
#[tokio::test]
async fn concurrent_first_requests_enqueue_twice_then_later_requests_reuse_a_task() {
    let state = crate::runtime::test_support::setup_state().await;
    let payload = payload();
    let display_name = preview_task_display_name(&payload, FILE_NAME);
    let barrier = tokio::sync::Barrier::new(2);
    let request = || async {
        aster_forge_tasks::ensure_active_task(
            || async {
                let latest = find_latest_preview_task(&state, &display_name).await;
                barrier.wait().await;
                latest
            },
            || enqueue_preview_task(&state, &display_name, &payload),
            || state.wake_background_task_dispatcher(),
        )
        .await
        .expect("ensure should succeed")
    };

    let mut wakes = state.background_task_dispatch_wakeup().observe();

    let (first, second) = tokio::join!(request(), request());

    // Wakes coalesce, so the race can only show that one happened.
    assert!(wakes.take(), "the racing inserts wake the dispatcher");

    for outcome in [first, second] {
        assert!(
            matches!(outcome, EnsuredTask::Enqueued(_)),
            "both racing requests insert: {outcome:?}"
        );
        assert_eq!(
            preview_task_state(outcome).unwrap(),
            TexturePreviewTaskState::Pending
        );
    }
    let raced = tasks(&state).await;
    assert_eq!(raced.len(), 2, "the race costs one redundant task");
    assert!(
        raced
            .iter()
            .all(|task| task.status == BackgroundTaskStatus::Pending
                && task.display_name == display_name)
    );

    assert_eq!(ensure(&state).await, TexturePreviewTaskState::Pending);
    assert_eq!(
        tasks(&state).await.len(),
        2,
        "a later request reuses a task"
    );
}
