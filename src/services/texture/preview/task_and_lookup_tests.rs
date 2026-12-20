#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
use crate::runtime::test_support;
use crate::services::ops::task::test_support::{run_due, tasks};
use crate::services::ops::task::types::TexturePreviewGenerateTaskPayload;
use aster_forge_tasks::TaskStatus;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;

/// Serializes the miss/Ready/failure cases below for their whole
/// lifetime: they share `default_skin::STEVE_HASH`'s preview key, and
/// `cargo test --lib` runs cases in parallel threads of one process, so
/// a case that seeds the cache would satisfy another case that needs a
/// miss or a failure path. nextest (per-case processes, as in CI) does
/// not share this hazard.
static PREVIEW_LRU_ISOLATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Isolated state: each test gets its own temp storage root so preview
/// objects never leak between tests or into the repository's data dir.
async fn test_state() -> crate::runtime::AppState {
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-preview-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).expect("preview test root should create");
    let mut config = crate::config::Config::default();
    config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
    config.server.temp_dir = root.join("tmp").to_string_lossy().into_owned();
    let database = test_support::connect_in_memory().await;
    test_support::setup_state_with_config(database, std::sync::Arc::new(config)).await
}

fn steve_payload(model: MinecraftTextureModel) -> TexturePreviewGenerateTaskPayload {
    TexturePreviewGenerateTaskPayload {
        texture_hash: default_skin::STEVE_HASH.to_string(),
        texture_model: model,
    }
}

fn expected_file_name(state: &crate::runtime::AppState, model: MinecraftTextureModel) -> String {
    let policy = state.runtime_config().texture_preview();
    preview_file_name(&policy.spec, model)
}

#[tokio::test]
async fn generate_renders_then_reports_reuse_for_default_skins() {
    let state = test_state().await;
    let payload = steve_payload(MinecraftTextureModel::Default);

    let first = generate_preview_object(&state, &payload)
        .await
        .expect("default skin generation should succeed");
    assert!(!first.reused_existing);
    let storage_key = preview_storage_key(&payload.texture_hash, &first.file_name);
    assert!(
        state
            .texture_storage()
            .exists(&storage_key)
            .await
            .expect("storage exists check should succeed"),
        "first generation must publish the cached object"
    );

    let second = generate_preview_object(&state, &payload)
        .await
        .expect("second generation should succeed");
    assert!(second.reused_existing, "second run must reuse the object");
    assert_eq!(second.file_name, first.file_name);
}

#[tokio::test]
async fn generate_renders_each_skin_model_under_its_own_file_name() {
    let state = test_state().await;

    // Each embedded default skin carries its own model: Steve is classic,
    // Alex is slim.
    let default = generate_preview_object(&state, &steve_payload(MinecraftTextureModel::Default))
        .await
        .expect("default-model render should succeed");
    let slim = generate_preview_object(
        &state,
        &TexturePreviewGenerateTaskPayload {
            texture_hash: default_skin::ALEX_HASH.to_string(),
            texture_model: MinecraftTextureModel::Slim,
        },
    )
    .await
    .expect("slim-model render should succeed");
    assert_ne!(default.file_name, slim.file_name);
    assert!(default.file_name.contains("default"));
    assert!(slim.file_name.contains("slim"));
}

#[tokio::test]
async fn generate_renders_the_variant_the_task_declares_even_when_rows_drifted() {
    let state = test_state().await;
    // Alex's embedded bytes resolve as `Slim`, but the task's model is the
    // variant contract: the run renders the declared posture under the
    // declared file name instead of refusing — a refusal would mark the
    // variant's task `Failed` terminally and a user switching back to the
    // old model could never regenerate it.
    let drifted = TexturePreviewGenerateTaskPayload {
        texture_hash: default_skin::ALEX_HASH.to_string(),
        texture_model: MinecraftTextureModel::Default,
    };

    let outcome = generate_preview_object(&state, &drifted)
        .await
        .expect("the task's declared variant must render");
    assert!(
        outcome.file_name.contains("default"),
        "the render follows the task's model, got {}",
        outcome.file_name
    );
    assert!(
        state
            .texture_storage()
            .exists(&preview_storage_key(
                default_skin::ALEX_HASH,
                &outcome.file_name
            ))
            .await
            .expect("storage exists check should succeed"),
        "the declared variant must be published"
    );
}

#[tokio::test]
async fn unknown_hash_fails_resolution_without_creating_tasks() {
    let state = test_state().await;
    let lookup = texture_preview_by_hash(
        &state,
        "1111111111111111111111111111111111111111111111111111111111111111",
        "whatever.png",
    )
    .await;
    assert!(lookup.is_err(), "unknown hashes must 404 before enqueueing");
    assert!(
        tasks(&state).await.is_empty(),
        "unknown-hash requests must not enqueue tasks"
    );
}

#[tokio::test]
async fn lookup_accepts_on_miss_and_ready_after_worker_generation() {
    let _cache_isolation = PREVIEW_LRU_ISOLATION.lock().await;
    preview_cache::clear_for_tests();
    let state = test_state().await;
    let model = MinecraftTextureModel::Default;
    let file_name = expected_file_name(&state, model);
    let payload = steve_payload(model);

    let lookup = texture_preview_by_hash(&state, default_skin::STEVE_HASH, &file_name)
        .await
        .expect("valid lookup should not error");
    assert!(
        matches!(lookup, TexturePreviewLookup::Accepted),
        "cache miss must hand off to the background task, not render inline"
    );

    // Worker-side execution flips the endpoint to Ready.
    generate_preview_object(&state, &payload)
        .await
        .expect("worker generation should succeed");
    let lookup = texture_preview_by_hash(&state, default_skin::STEVE_HASH, &file_name)
        .await
        .expect("second lookup should not error");
    let TexturePreviewLookup::Ready(preview) = lookup else {
        panic!("cached preview must be Ready, got Accepted");
    };
    assert!(preview.bytes.starts_with(b"\x89PNG"));
    assert_eq!(
        preview.storage_key,
        preview_storage_key(default_skin::STEVE_HASH, &file_name)
    );
}

#[tokio::test]
async fn filename_mismatch_returns_not_found_without_enqueueing() {
    let state = test_state().await;
    let lookup =
        texture_preview_by_hash(&state, default_skin::STEVE_HASH, "stale-fingerprint.png").await;
    assert!(lookup.is_err(), "spec-mismatched file names must 404");
    assert!(
        tasks(&state).await.is_empty(),
        "mismatched variants must not enqueue"
    );
}

#[tokio::test]
async fn ensure_is_idempotent_and_refuses_after_failure() {
    let _cache_isolation = PREVIEW_LRU_ISOLATION.lock().await;
    preview_cache::clear_for_tests();
    let state = test_state().await;
    // A hash that resolves to no texture and no embedded skin makes the
    // render fail for good, so the task ends failed.
    let model = MinecraftTextureModel::Slim;
    let file_name = expected_file_name(&state, model);
    let payload = TexturePreviewGenerateTaskPayload {
        texture_hash: "2".repeat(64),
        texture_model: model,
    };

    use crate::services::ops::task::texture_preview::{
        TexturePreviewTaskState, ensure_texture_preview_task,
    };
    let first = ensure_texture_preview_task(&state, &payload, &file_name)
        .await
        .expect("first ensure should enqueue");
    assert_eq!(first, TexturePreviewTaskState::Pending);
    let second = ensure_texture_preview_task(&state, &payload, &file_name)
        .await
        .expect("second ensure should keep the active task");
    assert_eq!(second, TexturePreviewTaskState::Pending);
    assert_eq!(
        tasks(&state).await.len(),
        1,
        "the second ensure must reuse the active task, not enqueue a duplicate"
    );

    // The render fails without a retry: the endpoint must learn the preview is unavailable
    // instead of answering 202 forever.
    assert_eq!(run_due(&state).await, 1);
    let failed = tasks(&state).await;
    assert_eq!(failed[0].lifecycle().phase.status(), TaskStatus::Failed);
    assert_eq!(
        failed[0].lifecycle().attempts,
        1,
        "a render failure does not retry"
    );

    let refused = ensure_texture_preview_task(&state, &payload, &file_name)
        .await
        .expect("ensure should not error on a failed task");
    assert_eq!(refused, TexturePreviewTaskState::Failed);
    assert_eq!(tasks(&state).await.len(), 1, "a failed task is not rebuilt");
}

/// The queued task runs on the consumers and the endpoint then serves the preview.
#[tokio::test]
async fn a_queued_preview_task_runs_to_success_and_the_preview_is_ready() {
    let _cache_isolation = PREVIEW_LRU_ISOLATION.lock().await;
    preview_cache::clear_for_tests();
    let state = test_state().await;
    let file_name = expected_file_name(&state, MinecraftTextureModel::Default);
    let lookup = texture_preview_by_hash(&state, default_skin::STEVE_HASH, &file_name)
        .await
        .expect("valid lookup should not error");
    assert!(matches!(lookup, TexturePreviewLookup::Accepted));

    assert_eq!(run_due(&state).await, 1);
    let done = tasks(&state).await;
    assert_eq!(done[0].lifecycle().phase.status(), TaskStatus::Succeeded);
    let output = done[0]
        .output::<crate::services::ops::task::TexturePreview>()
        .expect("the output should decode")
        .expect("a succeeded task has its output");
    assert_eq!(output.file_name, file_name);
    assert!(!output.reused_existing);

    let lookup = texture_preview_by_hash(&state, default_skin::STEVE_HASH, &file_name)
        .await
        .expect("lookup after the run should not error");
    assert!(matches!(lookup, TexturePreviewLookup::Ready(_)));
}
