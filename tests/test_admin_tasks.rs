//! Integration tests for administrator background task routes over AsterForge's task queue.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture sizes and counters are literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::test;
use aster_yggdrasil::types::yggdrasil::MinecraftTextureModel;
use chrono::Duration;
use serde_json::Value;

fn ids(items: &Value) -> Vec<i64> {
    items
        .as_array()
        .expect("items should be an array")
        .iter()
        .map(|item| item["id"].as_i64().expect("every entry has an id"))
        .collect()
}

#[actix_web::test]
async fn admin_task_routes_are_admin_only() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(app);
    let user_token = register_user!(
        app,
        "regular-user",
        "regular-user@example.com",
        "password1234"
    );

    for (method, uri) in [
        ("GET", "/api/v1/admin/tasks"),
        ("POST", "/api/v1/admin/tasks/1/retry"),
        ("POST", "/api/v1/admin/tasks/1/cancel"),
    ] {
        let request = |token: Option<&str>| {
            let mut req = if method == "GET" {
                crate::common::request::get()
            } else {
                crate::common::request::post()
            }
            .uri(uri);
            if let Some(token) = token {
                req = req.insert_header(common::bearer_header(token));
            }
            req.to_request()
        };
        assert_service_status!(app, request(None), 401);
        assert_service_status!(app, request(Some(&user_token)), 403);
    }

    let req = crate::common::request::get()
        .uri("/api/v1/tasks")
        .insert_header(common::bearer_header(admin_token))
        .to_request();
    assert_service_status!(app, req, 404);
}

/// List (newest first, filtered, the creator joined), retry a retryable failure, cancel a
/// queued task, and clean up finished ones, all through the HTTP API.
#[actix_web::test]
async fn admin_can_list_retry_cancel_and_clean_up_tasks() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);
    register_user!(
        app,
        "task-creator",
        "task-creator@example.com",
        "password1234"
    );
    let creator = common::accounts::account_by_identifier(&state, "task-creator")
        .await
        .expect("the creator exists and may sign in")
        .id();

    let failed = common::failed_retryable_task(&state, "Retryable task", 1).await;
    common::set_task_column(&state, failed, &format!("subject = 'user:{creator}'")).await;
    let queued = common::queue_preview_task(
        &state,
        common::STEVE_HASH,
        MinecraftTextureModel::Default,
        "queued.png",
        "Queued task",
    )
    .await;

    let req = crate::common::request::get()
        .uri("/api/v1/admin/tasks?limit=10&status=failed")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let item = &body["data"]["items"][0];
    assert_eq!(item["entry"], "task");
    assert_eq!(item["id"], failed);
    assert_eq!(item["kind"], "texture_preview_generate");
    assert_eq!(item["status"], "failed");
    assert_eq!(item["can_retry"], true);
    assert_eq!(item["creator_user_id"], creator);
    assert_eq!(item["creator"]["username"], "task-creator");
    assert_eq!(
        item["presentation"]["title"]["code"],
        "texture_preview_generate_hash"
    );

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/admin/tasks/{failed}/retry"))
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], failed);
    assert_eq!(body["data"]["status"], "pending");
    assert_eq!(body["data"]["creator"]["email"], "task-creator@example.com");
    assert_eq!(body["data"]["attempt_count"], 0);

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/admin/tasks/{queued}/cancel"))
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["status"], "canceling");

    // The retried task fails again for good; the cancellation is finished without a render.
    assert_eq!(common::run_due_tasks(&state).await, 2);
    let req = crate::common::request::post()
        .uri(&format!("/api/v1/admin/tasks/{queued}/cancel"))
        .insert_header(common::bearer_header(&token))
        .to_request();
    // Asking again changes nothing: the answer is the canceled task.
    let (status, body) = common::request::answer(&app, req).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["status"], "canceled");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/tasks/cleanup")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "finished_before": aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read") + Duration::minutes(1),
            "status": "canceled"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["removed"], 1);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/tasks/cleanup")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "finished_before": aster_yggdrasil::runtime::clock::system_clock()
                .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
                .expect("the system clock should read") + Duration::minutes(1),
            "status": "pending"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "task.cleanup_filter_invalid");

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/admin/tasks/{queued}/retry"))
        .insert_header(common::bearer_header(token))
        .to_request();
    assert_service_status!(app, req, 404);
}

/// Pages run newest first by id; the last page has no cursor.
#[actix_web::test]
async fn admin_tasks_page_by_id_newest_first() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);
    let mut queued = Vec::new();
    for variant in ["a.png", "b.png", "c.png"] {
        queued.push(
            common::queue_preview_task(
                &state,
                common::STEVE_HASH,
                MinecraftTextureModel::Default,
                variant,
                variant,
            )
            .await,
        );
    }
    queued.reverse();

    let req = crate::common::request::get()
        .uri("/api/v1/admin/tasks?limit=2")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first: Value = test::read_body_json(resp).await;
    assert_eq!(first["data"]["total"], 3);
    assert_eq!(ids(&first["data"]["items"]), queued[..2]);
    let after = first["data"]["next_cursor"]["id"]
        .as_i64()
        .expect("a full page has a cursor");

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/tasks?limit=2&after_id={after}"))
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rest: Value = test::read_body_json(resp).await;
    assert_eq!(ids(&rest["data"]["items"]), queued[2..]);
    assert!(rest["data"]["next_cursor"].is_null());
}

/// A row of a kind this version does not run stays listed in its place, by id.
#[actix_web::test]
async fn an_undecodable_task_is_listed_by_id() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);
    let id = common::queue_preview_task(
        &state,
        common::STEVE_HASH,
        MinecraftTextureModel::Default,
        "a.png",
        "a",
    )
    .await;
    common::set_task_column(&state, id, "kind = 'retired_kind'").await;

    let req = crate::common::request::get()
        .uri("/api/v1/admin/tasks")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["data"]["items"][0],
        serde_json::json!({ "entry": "undecodable", "id": id })
    );
}
