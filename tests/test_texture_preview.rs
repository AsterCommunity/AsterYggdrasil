//! 集成测试：texture preview 端点的后台生成契约（202 / 200 / 404）。
//!
//! 请求路径零渲染：cache miss 入队 `texture_preview_generate` 并回答 202，
//! worker 侧 dispatch 执行后才返回 200 immutable PNG。

#[macro_use]
mod common;

use actix_web::test;
use aster_yggdrasil::entities::background_task;
use aster_yggdrasil::services::texture::{self};
use aster_yggdrasil::types::task::BackgroundTaskStatus;
use sea_orm::EntityTrait;

const STEVE_HASH: &str = "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";

fn preview_url(state: &aster_yggdrasil::runtime::AppState, hash: &str) -> String {
    texture::current_texture_preview_url(
        state.runtime_config(),
        hash,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureType::Skin,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
    )
    .expect("steve hash must map to a preview url")
}

async fn pending_preview_tasks(
    state: &aster_yggdrasil::runtime::AppState,
) -> Vec<background_task::Model> {
    background_task::Entity::find()
        .all(state.writer_db())
        .await
        .expect("background task query should succeed")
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

    let req = test::TestRequest::get().uri(&url).to_request();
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
    assert_eq!(
        tasks[0].kind,
        aster_yggdrasil::types::task::BackgroundTaskKind::TexturePreviewGenerate
    );
    assert_eq!(tasks[0].status, BackgroundTaskStatus::Pending);

    // A second miss dedupes onto the active task instead of enqueueing again.
    let req = test::TestRequest::get().uri(&url).to_request();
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

    let req = test::TestRequest::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);

    // Worker side: the queue consumer claims and executes the preview task.
    let outcomes = common::run_pending_tasks_once(&state, 8)
        .await
        .expect("dispatch should run");
    assert!(
        !outcomes.is_empty(),
        "the queued preview task must dispatch"
    );
    let tasks = pending_preview_tasks(&state).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, BackgroundTaskStatus::Succeeded);
    assert!(
        tasks[0].result_json.is_some(),
        "the render must record its preview file name as the task result"
    );

    let req = test::TestRequest::get().uri(&url).to_request();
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
        "/api/v1/texture-previews/{}/stale.png",
        "1111111111111111111111111111111111111111111111111111111111111111"
    );
    let resp = test::call_service(&app, test::TestRequest::get().uri(&unknown).to_request()).await;
    assert_eq!(resp.status(), 404);

    let valid_url = preview_url(&state, STEVE_HASH);
    let stale_url = valid_url.replace(".png", "-stale.png");
    let resp =
        test::call_service(&app, test::TestRequest::get().uri(&stale_url).to_request()).await;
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

    let resp = test::call_service(&app, test::TestRequest::get().uri(&url).to_request()).await;
    assert_eq!(resp.status(), 202);

    let tasks = pending_preview_tasks(&state).await;
    assert_eq!(tasks.len(), 1);
    use sea_orm::{ActiveModelTrait, Set, Unchanged};
    let mut failed = background_task::ActiveModel {
        id: Unchanged(tasks[0].id),
        ..Default::default()
    };
    failed.status = Set(BackgroundTaskStatus::Failed);
    failed.last_error = Set(Some("source png is corrupt".to_string()));
    failed
        .update(state.writer_db())
        .await
        .expect("failure update should succeed");

    let resp = test::call_service(&app, test::TestRequest::get().uri(&url).to_request()).await;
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

#[actix_web::test]
async fn spawned_queue_consumer_executes_enqueued_preview_and_reports_ready() {
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    let (state, _storage_guard) = common::setup_with_isolated_storage().await;
    // `cargo test` shares one process per binary; drop entries from earlier
    // cases so miss/failure paths are not short-circuited by the cache.
    texture::clear_texture_byte_caches_for_tests();
    let app = create_test_app!(state.clone());
    let url = preview_url(&state, STEVE_HASH);

    let req = test::TestRequest::get().uri(&url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);

    let statuses = aster_yggdrasil::services::ops::task::consumer_statuses();
    assert_eq!(statuses.len(), 1, "one fallback lane, one runner status");
    let stop = tokio_util::sync::CancellationToken::new();
    let mut tasks = aster_forge_tasks::BackgroundTasks::new();
    aster_yggdrasil::services::ops::task::spawn_consumers(
        actix_web::web::Data::new(state.clone()),
        statuses.clone(),
        stop.clone(),
        &mut tasks,
    );

    // The runner's startup claim must pick the enqueued task up without any
    // explicit wakeup and drive it to a successful preview render.
    let rendered = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            let tasks = pending_preview_tasks(&state).await;
            if tasks
                .first()
                .is_some_and(|task| task.status == BackgroundTaskStatus::Succeeded)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(
        rendered.is_ok(),
        "spawned consumer must execute the queued preview task"
    );

    let task = &pending_preview_tasks(&state).await[0];
    assert!(
        task.result_json.is_some(),
        "preview result must record the rendered file name"
    );
    assert!(
        statuses
            .iter()
            .all(aster_forge_tasks::TaskRuntimeStatus::ready),
        "a claiming runner must report ready for health probes"
    );

    stop.cancel();
    tasks.shutdown().await;
    assert!(
        statuses.iter().all(|status| !status.ready()),
        "stopped runners must leave readiness so orchestrators rotate the instance"
    );
}

/// Each status of the latest task, on the configured database backend: an
/// active task is reused, a finished or canceled one is rebuilt (a preview
/// whose stored object was removed regenerates), all answering 202.
#[actix_web::test]
async fn latest_task_status_decides_between_reuse_and_rebuild() {
    use sea_orm::{ActiveModelTrait, Set, Unchanged};
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    for (status, rebuilt) in [
        (BackgroundTaskStatus::Processing, false),
        (BackgroundTaskStatus::Retry, false),
        (BackgroundTaskStatus::Succeeded, true),
        (BackgroundTaskStatus::Canceled, true),
    ] {
        let (state, _storage_guard) = common::setup_with_isolated_storage().await;
        texture::clear_texture_byte_caches_for_tests();
        let app = create_test_app!(state.clone());
        let url = preview_url(&state, STEVE_HASH);
        let resp = test::call_service(&app, test::TestRequest::get().uri(&url).to_request()).await;
        assert_eq!(resp.status(), 202, "{status:?}");
        let first = pending_preview_tasks(&state).await.remove(0);
        let mut update = background_task::ActiveModel {
            id: Unchanged(first.id),
            ..Default::default()
        };
        update.status = Set(status);
        update
            .update(state.writer_db())
            .await
            .expect("status update should succeed");

        let resp = test::call_service(&app, test::TestRequest::get().uri(&url).to_request()).await;
        assert_eq!(resp.status(), 202, "{status:?}");
        let tasks = pending_preview_tasks(&state).await;
        assert_eq!(tasks.len(), if rebuilt { 2 } else { 1 }, "{status:?}");
        if rebuilt {
            let rebuild = tasks
                .iter()
                .find(|task| task.id != first.id)
                .expect("the rebuild is a new row");
            assert_eq!(rebuild.status, BackgroundTaskStatus::Pending, "{status:?}");
            assert_eq!(rebuild.display_name, first.display_name, "{status:?}");
        }
    }
}

/// Concurrent first requests may both enqueue (preview tasks carry no dedupe
/// key), never more than one each, and every task they leave targets the same
/// variant; the next request then reuses an active task.
#[actix_web::test]
async fn concurrent_first_requests_leave_at_most_one_task_each() {
    let _cache_isolation = PREVIEW_CACHE_ISOLATION.lock().await;
    let (state, _storage_guard) = common::setup_with_isolated_storage().await;
    texture::clear_texture_byte_caches_for_tests();
    let app = create_test_app!(state.clone());
    let url = preview_url(&state, STEVE_HASH);

    let (first, second) = tokio::join!(
        test::call_service(&app, test::TestRequest::get().uri(&url).to_request()),
        test::call_service(&app, test::TestRequest::get().uri(&url).to_request()),
    );
    assert_eq!(first.status(), 202);
    assert_eq!(second.status(), 202);
    let tasks = pending_preview_tasks(&state).await;
    assert!((1..=2).contains(&tasks.len()), "{} tasks", tasks.len());
    assert!(
        tasks
            .iter()
            .all(|task| task.status == BackgroundTaskStatus::Pending
                && task.display_name == tasks[0].display_name)
    );

    let resp = test::call_service(&app, test::TestRequest::get().uri(&url).to_request()).await;
    assert_eq!(resp.status(), 202);
    assert_eq!(pending_preview_tasks(&state).await.len(), tasks.len());
}
