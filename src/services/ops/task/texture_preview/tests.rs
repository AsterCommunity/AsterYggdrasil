#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use aster_forge_tasks::{EnsuredTask, TaskStatus};
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;

use super::*;
use crate::services::ops::task::test_support::{STEVE_HASH, run_due, tasks};

/// A builtin skin, so a run renders without uploads; the hash decides whether
/// it succeeds (the built-in skin) or fails for good (no such texture).
fn payload(model: MinecraftTextureModel) -> TexturePreviewGenerateTaskPayload {
    TexturePreviewGenerateTaskPayload {
        texture_hash: STEVE_HASH.to_owned(),
        texture_model: model,
    }
}

/// A well-formed hash that resolves to no texture and no embedded skin: the
/// render fails terminally (no retry).
fn failing_payload() -> TexturePreviewGenerateTaskPayload {
    TexturePreviewGenerateTaskPayload {
        texture_hash: "3".repeat(64),
        texture_model: MinecraftTextureModel::Slim,
    }
}

const FILE_NAME: &str = "skin-3d-default-0000000000000000.png";

async fn state() -> AppState {
    let root = std::env::temp_dir().join(format!("ygg-preview-task-{}", uuid::Uuid::new_v4()));
    let mut config = crate::config::Config::default();
    config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
    config.server.temp_dir = root.join("tmp").to_string_lossy().into_owned();
    crate::runtime::test_support::setup_state_with_config(
        crate::runtime::test_support::connect_in_memory().await,
        std::sync::Arc::new(config),
    )
    .await
}

/// No task for the target: one pending task, under the preview kind, with the variant target.
#[tokio::test]
async fn no_task_enqueues_one() {
    let state = state().await;
    let answer =
        ensure_texture_preview_task(&state, &payload(MinecraftTextureModel::Default), FILE_NAME)
            .await
            .unwrap();
    assert_eq!(answer, TexturePreviewTaskState::Pending);
    let queued = tasks(&state).await;
    assert_eq!(queued.len(), 1);
    assert!(queued[0].is::<TexturePreview>());
    assert_eq!(queued[0].kind(), "texture_preview_generate");
    assert_eq!(queued[0].lifecycle().phase.status(), TaskStatus::Pending);
}

/// An active task is kept: a second ensure queues nothing.
#[tokio::test]
async fn an_active_task_is_kept() {
    let state = state().await;
    for _ in 0..2 {
        assert_eq!(
            ensure_texture_preview_task(
                &state,
                &payload(MinecraftTextureModel::Default),
                FILE_NAME
            )
            .await
            .unwrap(),
            TexturePreviewTaskState::Pending
        );
    }
    assert_eq!(tasks(&state).await.len(), 1);
}

/// A failed task is reported and not rebuilt; a succeeded one is replaced by a new task.
#[tokio::test]
async fn a_failed_task_is_reported_and_a_succeeded_one_rebuilt() {
    let state = state().await;
    let failing = failing_payload();
    ensure_texture_preview_task(&state, &failing, FILE_NAME)
        .await
        .unwrap();
    let succeeding = payload(MinecraftTextureModel::Default);
    let other_file = "skin-3d-default-1111111111111111.png";
    ensure_texture_preview_task(&state, &succeeding, other_file)
        .await
        .unwrap();
    assert_eq!(run_due(&state).await, 2);

    assert_eq!(
        ensure_texture_preview_task(&state, &failing, FILE_NAME)
            .await
            .unwrap(),
        TexturePreviewTaskState::Failed
    );
    assert_eq!(
        ensure_texture_preview_task(&state, &succeeding, other_file)
            .await
            .unwrap(),
        TexturePreviewTaskState::Pending,
        "a removed preview regenerates"
    );
    let statuses: Vec<TaskStatus> = tasks(&state)
        .await
        .iter()
        .map(|task| task.lifecycle().phase.status())
        .collect();
    assert_eq!(
        statuses,
        [
            TaskStatus::Pending,
            TaskStatus::Succeeded,
            TaskStatus::Failed
        ]
    );
}

/// A dedupe key held by a finished task (never set here) means nothing runs: unavailable.
#[test]
fn every_ensure_outcome_maps_to_an_answer() {
    assert_eq!(
        TexturePreviewTaskState::of(&EnsuredTask::Enqueued(())),
        TexturePreviewTaskState::Pending
    );
    assert_eq!(
        TexturePreviewTaskState::of(&EnsuredTask::AlreadyActive(())),
        TexturePreviewTaskState::Pending
    );
    assert_eq!(
        TexturePreviewTaskState::of(&EnsuredTask::PreviouslyFailed(())),
        TexturePreviewTaskState::Failed
    );
    assert_eq!(
        TexturePreviewTaskState::of(&EnsuredTask::DedupeKeyHeld(())),
        TexturePreviewTaskState::Failed
    );
}

/// Two first requests at once both answer 202; at most one redundant render is queued.
#[tokio::test]
async fn concurrent_first_requests_both_answer_pending() {
    let state = state().await;
    let request = payload(MinecraftTextureModel::Default);
    let (first, second) = tokio::join!(
        ensure_texture_preview_task(&state, &request, FILE_NAME),
        ensure_texture_preview_task(&state, &request, FILE_NAME),
    );
    assert_eq!(first.unwrap(), TexturePreviewTaskState::Pending);
    assert_eq!(second.unwrap(), TexturePreviewTaskState::Pending);
    assert!((1..=2).contains(&tasks(&state).await.len()));
}

/// The handler's failure classes: an outage retries (three attempts), anything else does not.
#[tokio::test]
async fn failures_retry_only_for_outages() {
    use aster_forge_tasks::TaskHandler as _;
    let handler = TexturePreview::new(state().await);
    assert_eq!(TexturePreview::MAX_ATTEMPTS.get(), 3);
    for (error, class) in [
        (
            AsterError::database_connection("down"),
            TaskRetryClass::Auto,
        ),
        (
            AsterError::internal_error("s3 upload timed out"),
            TaskRetryClass::Auto,
        ),
        (
            AsterError::DatabaseOperationClassified {
                message: "write failed".to_owned(),
                kind: aster_forge_db::DatabaseErrorKind::Deadlock,
            },
            TaskRetryClass::Auto,
        ),
        (
            AsterError::validation_error("invalid png"),
            TaskRetryClass::Never,
        ),
        (
            AsterError::record_not_found("texture"),
            TaskRetryClass::Never,
        ),
    ] {
        let failure = handler.failure(&error);
        assert_eq!(failure.class(), class, "{error:?}");
        assert_eq!(failure.code(), error.code());
    }
}

/// An imported task's payload carries the old envelope's `kind` tag; it decodes as the kind's
/// payload unchanged, so imported tasks run.
#[test]
fn an_imported_payload_decodes() {
    let stored = format!(
        r#"{{"kind":"texture_preview_generate","texture_hash":"{STEVE_HASH}","texture_model":"slim"}}"#
    );
    let decoded: TexturePreviewGenerateTaskPayload = serde_json::from_str(&stored).unwrap();
    assert_eq!(decoded, payload(MinecraftTextureModel::Slim));
}

/// Enqueue and execution emit the product's task lifecycle events with phase and identifiers.
#[tokio::test]
async fn task_enqueue_and_run_emit_lifecycle_events() {
    use aster_forge_logging::test_support::CapturedLogs;

    let state = state().await;
    let logs = CapturedLogs::new();
    logs.capture_future(ensure_texture_preview_task(
        &state,
        &payload(MinecraftTextureModel::Default),
        FILE_NAME,
    ))
    .await
    .unwrap();
    let events = logs.events();
    let ensured = events
        .iter()
        .find(|event| event.message == "texture preview task ensured")
        .unwrap_or_else(|| panic!("missing ensure event: {}", logs.text()));
    assert_eq!(ensured.field("phase"), Some("enqueue_committed"));
    assert_eq!(ensured.field("task_kind"), Some("texture_preview_generate"));
    assert!(ensured.field("task_id").is_some());

    let run_logs = CapturedLogs::new();
    let claimed = run_logs.capture_future(run_due(&state)).await;
    assert_eq!(claimed, 1);
    let events = run_logs.events();
    let started = events
        .iter()
        .find(|event| event.message == "background task started")
        .unwrap_or_else(|| panic!("missing start event: {}", run_logs.text()));
    assert_eq!(started.field("task_kind"), Some("texture_preview_generate"));
    assert_eq!(started.field("attempt"), Some("0"));
    assert!(started.field("task_id").is_some());
    let completed = events
        .iter()
        .find(|event| event.message == "background task completed")
        .unwrap_or_else(|| panic!("missing completion event: {}", run_logs.text()));
    assert_eq!(
        completed.field("task_kind"),
        Some("texture_preview_generate")
    );
    assert!(completed.field("duration_ms").is_some());
    assert_eq!(completed.field("reused_existing"), Some("false"));
}
