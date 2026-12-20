//! 集成测试：texture preview 端点的后台生成契约（202 / 200 / 404）。
//!
//! 请求路径零渲染：cache miss 入队 `texture_preview_generate` 并回答 202，
//! worker 侧 dispatch 执行后才返回 200 immutable PNG。
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::test;
use aster_forge_api::PageLimit;
use aster_forge_tasks::{TaskEntry, TaskFilter, TaskStatus, TaskView};
use aster_yggdrasil::services::ops::task::TexturePreview;
use aster_yggdrasil::services::texture::{self};
use common::STEVE_HASH;

fn preview_url(state: &aster_yggdrasil::runtime::AppState, hash: &str) -> String {
    texture::current_texture_preview_url(
        state.runtime_config(),
        hash,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureType::Skin,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
    )
    .expect("steve hash must map to a preview url")
}

async fn pending_preview_tasks(state: &aster_yggdrasil::runtime::AppState) -> Vec<TaskView> {
    state
        .task_queue()
        .list(&TaskFilter::default(), PageLimit::new(100, 100), None)
        .await
        .expect("the task list should read")
        .items
        .into_iter()
        .map(|entry| match entry {
            TaskEntry::Task(task) => task,
            TaskEntry::Undecodable(id) => panic!("task {id} does not decode"),
        })
        .collect()
}

fn status(task: &TaskView) -> TaskStatus {
    task.lifecycle().phase.status()
}

/// Serializes the cases below for the whole test lifetime.
///
/// The preview byte cache is process-wide and its keys are derived from the
/// texture hash alone, so `cargo test` running cases in parallel threads of
/// one process could let a case seed a key another case needs to see as a
/// miss or a failure mid-flight. nextest (per-case processes, as in CI) does
/// not share this hazard; the lock exists for plain `cargo test` runs.
static PREVIEW_CACHE_ISOLATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[actix_web::test]
async fn preview_cache_miss_enqueues_task_and_answers_202() {
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    let (state, _storage_guard) = common::setup_with_isolated_storage().await;
    // `cargo test` shares one process per binary; drop entries from earlier
    // cases so miss/failure paths are not short-circuited by the cache.
    texture::clear_texture_byte_caches_for_tests();
    let app = create_test_app!(state.clone());
    let url = preview_url(&state, STEVE_HASH);

    let req = crate::common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);
    assert_eq!(
        resp.headers()
            .get("Retry-After")
            .and_then(|value| value.to_str().ok()),
        Some("2"),
        "202 must carry Retry-After for clients"
    );
    assert_eq!(resp.headers().get("Content-Type"), None);

    let tasks = pending_preview_tasks(&state).await;
    assert_eq!(tasks.len(), 1, "cache miss must enqueue exactly one task");
    assert!(tasks[0].is::<TexturePreview>());
    assert_eq!(status(&tasks[0]), TaskStatus::Pending);

    // A second miss dedupes onto the active task instead of enqueueing again.
    let req = crate::common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);
    assert_eq!(pending_preview_tasks(&state).await.len(), 1);
}

#[actix_web::test]
async fn worker_dispatch_renders_and_the_next_request_is_200_immutable() {
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    let (state, _storage_guard) = common::setup_with_isolated_storage().await;
    // `cargo test` shares one process per binary; drop entries from earlier
    // cases so miss/failure paths are not short-circuited by the cache.
    texture::clear_texture_byte_caches_for_tests();
    let app = create_test_app!(state.clone());
    let url = preview_url(&state, STEVE_HASH);

    let req = crate::common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);

    // Worker side: the queue consumer claims and executes the preview task.
    assert_eq!(
        common::run_due_tasks(&state).await,
        1,
        "the queued preview task must run"
    );
    let tasks = pending_preview_tasks(&state).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(status(&tasks[0]), TaskStatus::Succeeded);
    assert!(
        tasks[0].output::<TexturePreview>().unwrap().is_some(),
        "the render must record its preview file name as the task result"
    );

    let req = crate::common::request::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("Cache-Control")
            .and_then(|value| value.to_str().ok()),
        Some(texture::TEXTURE_PREVIEW_CACHE_CONTROL),
        "cached previews must be immutable"
    );
    let body = test::read_body(resp).await;
    assert!(body.starts_with(b"\x89PNG"), "preview must be a PNG");
}

#[actix_web::test]
async fn unknown_hash_and_stale_file_name_return_404_without_enqueueing() {
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    let (state, _storage_guard) = common::setup_with_isolated_storage().await;
    // `cargo test` shares one process per binary; drop entries from earlier
    // cases so miss/failure paths are not short-circuited by the cache.
    texture::clear_texture_byte_caches_for_tests();
    let app = create_test_app!(state.clone());

    let unknown = format!(
        "/api/v1/pub/texture-previews/{}/stale.png",
        "1111111111111111111111111111111111111111111111111111111111111111"
    );
    let resp = test::call_service(
        &app,
        crate::common::request::get().uri(&unknown).to_request(),
    )
    .await;
    assert_eq!(resp.status(), 404);

    let valid_url = preview_url(&state, STEVE_HASH);
    let stale_url = valid_url.replace(".png", "-stale.png");
    let resp = test::call_service(
        &app,
        crate::common::request::get().uri(&stale_url).to_request(),
    )
    .await;
    assert_eq!(resp.status(), 404, "spec-mismatched file names must 404");

    assert!(
        pending_preview_tasks(&state).await.is_empty(),
        "404 paths must not enqueue generation tasks"
    );
}

#[actix_web::test]
async fn failed_generation_answers_404_instead_of_202() {
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    let (state, _storage_guard) = common::setup_with_isolated_storage().await;
    // `cargo test` shares one process per binary; drop entries from earlier
    // cases so miss/failure paths are not short-circuited by the cache.
    texture::clear_texture_byte_caches_for_tests();
    let app = create_test_app!(state.clone());
    let url = preview_url(&state, STEVE_HASH);

    let resp = test::call_service(&app, crate::common::request::get().uri(&url).to_request()).await;
    assert_eq!(resp.status(), 202);

    let tasks = pending_preview_tasks(&state).await;
    assert_eq!(tasks.len(), 1);
    // The render failed for good (a corrupt source, say).
    common::set_task_column(
        &state,
        tasks[0].id(),
        "status = 'failed', finished_at = updated_at, failure_retry = 'never', \
         last_error = 'source png is corrupt'",
    )
    .await;

    let resp = test::call_service(&app, crate::common::request::get().uri(&url).to_request()).await;
    assert_eq!(
        resp.status(),
        404,
        "failed generation must stop the retry loop"
    );
    assert_eq!(
        pending_preview_tasks(&state).await.len(),
        1,
        "a failed task must not be re-enqueued by request traffic"
    );
}
