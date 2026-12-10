use super::*;
use crate::runtime::test_support;
use crate::services::ops::task::texture_preview::{
    TexturePreviewTaskState, ensure_texture_preview_task,
};
use crate::services::ops::task::types::TexturePreviewGenerateTaskPayload;
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::task::BackgroundTaskStatus;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;
use sea_orm::{ActiveModelTrait, EntityTrait, Set, Unchanged};

async fn test_state() -> crate::runtime::AppState {
    let root = std::env::temp_dir().join(format!(
        "asteryggdrasil-preview-variant-test-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).expect("variant test root should create");
    let mut config = crate::config::Config::default();
    config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
    config.server.temp_dir = root.join("tmp").to_string_lossy().into_owned();
    let database = test_support::connect_in_memory().await;
    test_support::setup_state_with_config(database, std::sync::Arc::new(config)).await
}

fn expected_file_name(state: &crate::runtime::AppState, model: MinecraftTextureModel) -> String {
    let policy = state.runtime_config().texture_preview();
    preview_file_name(&policy.spec, model)
}

#[tokio::test]
async fn a_failed_variant_does_not_block_a_new_variant_after_a_spec_change() {
    let state = test_state().await;
    let payload = TexturePreviewGenerateTaskPayload {
        texture_hash: default_skin::STEVE_HASH.to_string(),
        texture_model: MinecraftTextureModel::Default,
    };

    // Variant A (current spec) fails terminally.
    let file_a = expected_file_name(&state, MinecraftTextureModel::Default);
    assert_eq!(
        ensure_texture_preview_task(&state, &payload, &file_a)
            .await
            .expect("variant A ensure should succeed"),
        TexturePreviewTaskState::Pending
    );
    let tasks = background_task::Entity::find()
        .all(state.writer_db())
        .await
        .expect("task query should succeed");
    assert_eq!(tasks.len(), 1);
    let mut failed = background_task::ActiveModel {
        id: Unchanged(tasks[0].id),
        ..Default::default()
    };
    failed.status = Set(BackgroundTaskStatus::Failed);
    failed.last_error = Set(Some("render failed".to_string()));
    failed
        .update(state.writer_db())
        .await
        .expect("failure update should succeed");

    // Same variant stays refused.
    assert_eq!(
        ensure_texture_preview_task(&state, &payload, &file_a)
            .await
            .expect("ensure should not error"),
        TexturePreviewTaskState::Failed
    );

    // A new variant (different spec fingerprint -> different file name)
    // must be enqueuable: the old failure belongs to a variant that will
    // never be requested again.
    let file_b = file_a.replace(".png", "-newspec.png");
    assert_eq!(
        ensure_texture_preview_task(&state, &payload, &file_b)
            .await
            .expect("variant B ensure should succeed"),
        TexturePreviewTaskState::Pending,
        "a new variant must not inherit the old variant's failure"
    );
    let tasks = background_task::Entity::find()
        .all(state.writer_db())
        .await
        .expect("task query should succeed");
    assert_eq!(tasks.len(), 2, "variant B must get its own task record");
}
