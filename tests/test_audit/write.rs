//! Audit entries recorded by sign-in, task and mail actions.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn audit_log_persists_external_auth_provider_entry() {
    let state = common::setup().await;

    audit::log(
        &state,
        &audit::AuditContext {
            user_id: 42,
            ip_address: None,
            user_agent: None,
        },
        audit::AuditAction::AdminTestExternalAuthProvider,
        audit::AuditEntityType::ExternalAuthProvider,
        None,
        Some("draft"),
        Some(serde_json::json!({
            "provider_kind": "oidc",
            "key": "draft",
            "success": true,
        })),
    )
    .await;
    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }

    let entry = latest_audit_entry(&state, audit::AuditAction::AdminTestExternalAuthProvider).await;

    assert_eq!(entry.user_id, 42);
    assert_eq!(
        entry.entity_type,
        audit::AuditEntityType::ExternalAuthProvider
    );
    assert_eq!(entry.entity_name.as_deref(), Some("draft"));
    let details: Value = serde_json::from_str(entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["provider_kind"], "oidc");
    assert_eq!(details["key"], "draft");
    assert_eq!(details["success"], true);
}

#[actix_web::test]
async fn admin_task_cleanup_records_audit_log() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    let finished_before = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/tasks/cleanup")
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "finished_before": finished_before,
            "kind": "texture_preview_generate",
            "status": "failed",
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?action=admin_cleanup_tasks&limit=1")
        .insert_header(common::bearer_header(token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);

    let cleanup_entry = &body["data"]["items"][0];
    assert_eq!(cleanup_entry["action"], "admin_cleanup_tasks");
    assert_eq!(cleanup_entry["entity_type"], "task");
    assert_eq!(
        cleanup_entry["presentation"]["detail"]["code"],
        "tasks_cleanup_finished"
    );
    let details: Value = serde_json::from_str(cleanup_entry["details"].as_str().unwrap()).unwrap();
    assert_eq!(details["removed"], 0);
    assert!(details["finished_before"].is_string());
    assert_eq!(details["kind"], "texture_preview_generate");
    assert_eq!(details["status"], "failed");
}

#[actix_web::test]
async fn admin_task_retry_records_audit_log() {
    let state = common::setup().await;
    let state_for_insert = state.clone();
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    let task_id = common::failed_retryable_task(&state_for_insert, "Retry audit task", 2).await;

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/admin/tasks/{task_id}/retry"))
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?action=task_retry&limit=1")
        .insert_header(common::bearer_header(token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);

    let retry_entry = &body["data"]["items"][0];
    assert_eq!(retry_entry["action"], "task_retry");
    assert_eq!(retry_entry["entity_type"], "task");
    assert_eq!(retry_entry["entity_id"], task_id);
    assert_eq!(retry_entry["entity_name"], "Retry audit task");
    assert_eq!(
        retry_entry["presentation"]["detail"]["code"],
        "task_retry_scheduled"
    );
    let details: Value = serde_json::from_str(retry_entry["details"].as_str().unwrap()).unwrap();
    assert_eq!(details["kind"], "texture_preview_generate");
    assert_eq!(details["previous_attempt_count"], 2);
}

#[actix_web::test]
async fn mail_outbox_dispatch_records_delivery_audit_logs() {
    let (state, _mailbox) = common::setup_with_mailbox().await;
    let sent_id = queue_activation_mail(&state, "audit-mail-sent", "token-123").await;

    let stats = state
        .mail_outbox()
        .dispatch_pass()
        .await
        .expect("mail outbox dispatch should succeed");

    assert_eq!(stats.claimed, 1);
    assert_eq!(stats.sent, 1);
    let sent_entry = latest_audit_entry(&state, audit::AuditAction::MailSend).await;
    assert_eq!(sent_entry.user_id, 0);
    assert_eq!(sent_entry.entity_type, audit::AuditEntityType::Mail);
    assert_eq!(sent_entry.entity_id, Some(sent_id));
    assert_eq!(sent_entry.entity_name.as_deref(), Some("mail"));
    let sent_details: Value = serde_json::from_str(sent_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(sent_details["to_address"], "audit-mail@example.com");
    assert_eq!(sent_details["template_code"], "register_activation");
    assert_eq!(sent_details["to_name"], "Audit Mail");
    assert_eq!(sent_details["outbox_id"], sent_id);
    assert_eq!(sent_details["attempt_count"], 1);

    // A mail whose every delivery fails is retried until its sixth attempt fails it for good;
    // the store's clock moves past each retry delay.
    let clock = ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let state = common::setup_with_clock(&clock, Arc::new(FailingMailSender)).await;
    let failed_id = queue_activation_mail(&state, "audit-mail-failed", "token-456").await;
    let mut failed = 0;
    for attempt in 1..=6 {
        let stats = state
            .mail_outbox()
            .dispatch_pass()
            .await
            .expect("mail outbox dispatch should handle a delivery failure");
        assert_eq!(stats.claimed, 1, "attempt {attempt} claims the mail");
        failed += stats.failed;
        clock.advance(chrono::TimeDelta::hours(2));
    }
    assert_eq!(failed, 1, "only the last attempt fails the mail for good");
    let stored = state
        .mail_outbox_store()
        .find(failed_id)
        .await
        .expect("the row should read")
        .expect("the row should exist");
    assert_eq!(stored.status, MailOutboxStatus::Failed);

    let failed_entry = latest_audit_entry(&state, audit::AuditAction::MailDeliveryFailed).await;
    assert_eq!(failed_entry.user_id, 0);
    assert_eq!(failed_entry.entity_type, audit::AuditEntityType::Mail);
    assert_eq!(failed_entry.entity_id, Some(failed_id));
    let failed_details: Value =
        serde_json::from_str(failed_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(failed_details["to_address"], "audit-mail@example.com");
    assert_eq!(failed_details["template_code"], "register_activation");
    assert_eq!(failed_details["outbox_id"], failed_id);
    assert_eq!(failed_details["attempt_count"], 6);
    assert!(failed_details["error"].is_string());
}
