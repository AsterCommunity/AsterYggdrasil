//! Integration tests for audit logging.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::test;
use aster_forge_audit::AuditLogCreate;
use aster_forge_mail::{
    MailDeliveryError, MailMessage, MailOutboxStatus, MailSendResult, MailSendTimeout, MailSender,
    MailSupersede,
};
use aster_forge_utils::idempotency_key::IdempotencyKey;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil::config::branding::BRANDING_TITLE;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::mail::template::MailTemplatePayload;
use aster_yggdrasil::services::ops::audit;
use async_trait::async_trait;
use chrono::{Duration, Utc};
use serde_json::Value;
use std::sync::Arc;

fn find_action<'a>(items: &'a [Value], action: &str) -> &'a Value {
    items
        .iter()
        .find(|item| item["action"] == action)
        .unwrap_or_else(|| {
            panic!(
                "audit log should contain {action}, got {:?}",
                items
                    .iter()
                    .map(|item| item["action"].as_str().unwrap_or("<non-string>"))
                    .collect::<Vec<_>>()
            )
        })
}

struct FailingMailSender;

#[async_trait]
impl MailSender for FailingMailSender {
    async fn send(&self, _message: MailMessage) -> MailSendResult<()> {
        Err(MailDeliveryError::TimedOut {
            timeout: MailSendTimeout::DEFAULT,
        })
    }

    fn send_timeout(&self) -> MailSendTimeout {
        MailSendTimeout::DEFAULT
    }
}

/// Queues an activation mail to `audit-mail@example.com` in its own transaction; returns the
/// row id.
async fn queue_activation_mail(state: &AppState, key: &str, token: &str) -> i64 {
    let request =
        MailTemplatePayload::register_activation("alice", "alice", token, "AsterYggdrasil")
            .outbox_create(
                IdempotencyKey::parse(key).expect("the test key should parse"),
                "audit-mail@example.com",
                Some("Audit Mail"),
                MailSupersede::Never,
            )
            .expect("the outbox request should build");
    let txn = aster_forge_db::transaction::begin_write(state.writer_db())
        .await
        .expect("the test transaction should begin");
    let outcome = state
        .mail_outbox_store()
        .create_in(&txn, request)
        .await
        .expect("the mail should queue");
    aster_forge_db::transaction::commit(txn)
        .await
        .expect("the test transaction should commit");
    outcome.entry().id
}

/// The newest audit entry recorded with `action`.
async fn latest_audit_entry(state: &AppState, action: audit::AuditAction) -> audit::AuditLogEntry {
    common::audit_entries(state, action)
        .await
        .into_iter()
        .next()
        .expect("audit log entry should exist")
}

async fn user_id_by_username(state: &AppState, username: &str) -> i64 {
    common::accounts::account_by_identifier(state, username)
        .await
        .unwrap_or_else(|| panic!("test user {username} should exist"))
        .id()
}

/// Records one account audit entry dated `created_at`: the store dates it by `clock`, set to
/// that time for the write and put back afterwards. Returns the entry's id.
#[expect(
    clippy::too_many_arguments,
    reason = "a test fixture naming every column the account audit filters read"
)]
async fn insert_account_audit_entry(
    state: &AppState,
    clock: &ManualClock,
    user_id: i64,
    action: audit::AuditAction,
    entity_type: audit::AuditEntityType,
    entity_id: i64,
    entity_name: &str,
    created_at: chrono::DateTime<Utc>,
) -> i64 {
    let now = aster_forge_db::clock::Clock::new(std::sync::Arc::new(clock.clone()))
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the manual clock should read");
    clock.set(created_at);
    let request = AuditLogCreate {
        idempotency_key: IdempotencyKey::parse(&format!(
            "account-audit-test:{user_id}:{entity_name}:{}",
            action.as_str()
        ))
        .expect("the test key should parse"),
        user_id,
        action: action.as_str().to_string(),
        entity_type: entity_type.as_str().to_string(),
        entity_id: Some(entity_id),
        entity_name: Some(entity_name.to_string()),
        details: Some(
            serde_json::json!({
                "entity_name": entity_name,
                "source": "account-audit-test",
            })
            .to_string(),
        ),
        ip_address: Some("127.0.0.1".to_string()),
        user_agent: Some("account-audit-test".to_string()),
    };
    let txn = aster_forge_db::transaction::begin_write(state.writer_db())
        .await
        .expect("the test transaction should begin");
    let id = state
        .audit_store()
        .create_in(&txn, request)
        .await
        .expect("test audit log should insert")
        .entry()
        .id;
    aster_forge_db::transaction::commit(txn)
        .await
        .expect("the test transaction should commit");
    clock.set(now);
    id
}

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
async fn admin_audit_logs_are_admin_only() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let user_token = register_user!(app, "audit-user", "audit-user@example.com", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs")
        .to_request();
    assert_service_status!(app, req, 401);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs")
        .insert_header(common::bearer_header(user_token))
        .to_request();
    assert_service_status!(app, req, 403);
}

#[actix_web::test]
async fn account_audit_logs_are_limited_to_current_user() {
    let state = common::setup().await;
    let audit_writer = state.audit_writer().clone();
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let alice_token = register_user!(
        app,
        "audit-alice",
        "audit-alice@example.com",
        "password1234"
    );
    let bob_token = register_user!(app, "audit-bob", "audit-bob@example.com", "password1234");

    // Account audit queries rely on eventual visibility of the buffered
    // writer; flush explicitly so this test exercises the permission
    // boundary against already-committed records.
    audit::flush_audit_writer(&audit_writer).await;

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs")
        .to_request();
    assert_service_status!(app, req, 401);

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?limit=20")
        .insert_header(common::bearer_header(&alice_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"]
        .as_array()
        .expect("account audit log items should be an array");
    assert!(items.iter().any(|item| item["action"] == "user_register"));
    assert!(
        items
            .iter()
            .all(|item| item["user"]["username"] == "audit-alice"),
        "account audit endpoint must not expose other users: {items:?}"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?limit=20")
        .insert_header(common::bearer_header(&bob_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"]
        .as_array()
        .expect("account audit log items should be an array");
    assert!(
        items
            .iter()
            .all(|item| item["user"]["username"] == "audit-bob"),
        "account audit endpoint must not expose other users: {items:?}"
    );
}

#[actix_web::test]
async fn account_audit_logs_clamp_limit_and_apply_offset() {
    let clock = ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let state = common::setup_with_clock(
        &clock,
        aster_forge_mail::testing::MemoryMailSender::default().sender(),
    )
    .await;
    let state_for_insert = state.clone();
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let token = register_user!(
        app,
        "audit-page-user",
        "audit-page-user@example.com",
        "password1234"
    );
    let user_id = user_id_by_username(&state_for_insert, "audit-page-user").await;
    let base = chrono::DateTime::parse_from_rfc3339("2035-01-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    for index in 0..105 {
        insert_account_audit_entry(
            &state_for_insert,
            &clock,
            user_id,
            audit::AuditAction::MinecraftProfileCreate,
            audit::AuditEntityType::MinecraftProfile,
            10_000 + index,
            &format!("PagedProfile{index:03}"),
            base + Duration::seconds(index),
        )
        .await;
    }

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?action=minecraft_profile_create&limit=9999")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 105);
    assert_eq!(
        body["data"]["items"].as_array().unwrap().len(),
        100,
        "account audit list should clamp oversized page requests"
    );
    let cursor = body["data"]["next_cursor"].clone();
    assert!(cursor.is_object(), "first page should expose a next cursor");
    let cursor_value = cursor["value"].as_str().unwrap();
    let cursor_id = cursor["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/account/audit-logs?action=minecraft_profile_create&limit=9999&after_created_at={cursor_value}&after_id={cursor_id}",
        ))
        .insert_header(common::bearer_header(token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 105);
    assert_eq!(
        body["data"]["items"].as_array().unwrap().len(),
        5,
        "cursor should page within the current user's filtered audit logs"
    );
}

#[actix_web::test]
async fn account_audit_logs_filter_by_rfc3339_bounds_and_entity_fields() {
    let clock = ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let state = common::setup_with_clock(
        &clock,
        aster_forge_mail::testing::MemoryMailSender::default().sender(),
    )
    .await;
    let state_for_insert = state.clone();
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let token = register_user!(
        app,
        "audit-filter",
        "audit-filter-user@example.com",
        "password1234"
    );
    let user_id = user_id_by_username(&state_for_insert, "audit-filter").await;
    let base = chrono::DateTime::parse_from_rfc3339("2035-02-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let before_match_id = insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::MinecraftTextureUpload,
        audit::AuditEntityType::MinecraftTexture,
        20_001,
        "BoundaryBefore",
        base,
    )
    .await;
    let lower_bound_id = insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::MinecraftTextureUpload,
        audit::AuditEntityType::MinecraftTexture,
        20_002,
        "BoundaryLower",
        base + Duration::minutes(1),
    )
    .await;
    let upper_bound_id = insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::MinecraftTextureUpload,
        audit::AuditEntityType::MinecraftTexture,
        20_003,
        "BoundaryUpper",
        base + Duration::minutes(2),
    )
    .await;
    let after_match_id = insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::MinecraftTextureUpload,
        audit::AuditEntityType::MinecraftTexture,
        20_004,
        "BoundaryAfter",
        base + Duration::minutes(3),
    )
    .await;
    insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::MinecraftProfileCreate,
        audit::AuditEntityType::MinecraftProfile,
        20_002,
        "WrongAction",
        base + Duration::minutes(1),
    )
    .await;

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?action=minecraft_texture_upload&entity_type=minecraft_texture&after=2035-02-01T00:01:00Z&before=2035-02-01T00:02:00Z&limit=20")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let item_ids = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(item_ids, vec![upper_bound_id, lower_bound_id]);
    assert!(
        !item_ids.contains(&before_match_id) && !item_ids.contains(&after_match_id),
        "RFC3339 bounds should be inclusive and exclude values outside the window"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?action=minecraft_texture_upload&entity_type=minecraft_texture&entity_id=20002&limit=20")
        .insert_header(common::bearer_header(token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["id"], lower_bound_id);
}

#[actix_web::test]
async fn account_audit_logs_accept_admin_shape_sort_query() {
    let clock = ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let state = common::setup_with_clock(
        &clock,
        aster_forge_mail::testing::MemoryMailSender::default().sender(),
    )
    .await;
    let state_for_insert = state.clone();
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let token = register_user!(
        app,
        "audit-sort-user",
        "audit-sort-user@example.com",
        "password1234"
    );
    let other_token = register_user!(
        app,
        "audit-sort-other",
        "audit-sort-other@example.com",
        "password1234"
    );
    let user_id = user_id_by_username(&state_for_insert, "audit-sort-user").await;
    let other_user_id = user_id_by_username(&state_for_insert, "audit-sort-other").await;
    let base = chrono::DateTime::parse_from_rfc3339("2035-04-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::UserLogout,
        audit::AuditEntityType::AuthSession,
        40_001,
        "SortLogout",
        base,
    )
    .await;
    insert_account_audit_entry(
        &state_for_insert,
        &clock,
        user_id,
        audit::AuditAction::MinecraftProfileCreate,
        audit::AuditEntityType::MinecraftProfile,
        40_002,
        "SortProfile",
        base + Duration::seconds(1),
    )
    .await;
    insert_account_audit_entry(
        &state_for_insert,
        &clock,
        other_user_id,
        audit::AuditAction::ConfigUpdate,
        audit::AuditEntityType::SystemConfig,
        40_003,
        "OtherUserConfig",
        base + Duration::seconds(2),
    )
    .await;

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?limit=20")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let actions = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["action"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert!(
        actions
            .iter()
            .any(|action| action == "minecraft_profile_create")
    );
    assert!(actions.iter().any(|action| action == "user_logout"));
    assert!(
        !actions.iter().any(|action| action == "config_update"),
        "query must not bypass current-user scoping: {actions:?}"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/account/audit-logs?limit=20")
        .insert_header(common::bearer_header(other_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn account_overview_returns_recent_current_user_activity() {
    let state = common::setup().await;
    let audit_writer = state.audit_writer().clone();
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let token = register_user!(
        app,
        "overview-user",
        "overview-user@example.com",
        "password1234"
    );
    let _login_token = login_user!(app, "overview-user", "password1234");

    for name in ["OverviewOne", "OverviewTwo"] {
        let req = crate::common::request::post()
            .uri("/api/v1/profiles/minecraft")
            .insert_header(common::bearer_header(&token))
            .set_json(serde_json::json!({ "name": name }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200, "profile {name} should be created");
    }

    // Account overview activity relies on eventual visibility of the
    // buffered writer; flush explicitly so the slice reflects the
    // operations performed above.
    audit::flush_audit_writer(&audit_writer).await;

    let req = crate::common::request::get()
        .uri("/api/v1/account/overview")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["recent_activity"]
        .as_array()
        .expect("recent activity should be an array");
    assert_eq!(body["data"]["profile_count"], 2);
    assert!(!items.is_empty());
    assert!(
        items
            .iter()
            .all(|item| item["user"]["username"] == "overview-user"),
        "overview activity must be scoped to current user: {items:?}"
    );
    assert!(
        items.len() <= 5,
        "overview should return a small recent activity slice"
    );
}

#[actix_web::test]
async fn account_overview_returns_latest_five_current_user_activities() {
    let clock = ManualClock::new(
        aster_yggdrasil::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read"),
    );
    let state = common::setup_with_clock(
        &clock,
        aster_forge_mail::testing::MemoryMailSender::default().sender(),
    )
    .await;
    let state_for_insert = state.clone();
    let app = create_test_app!(state);
    let _admin_token = setup_admin!(app);
    let token = register_user!(
        app,
        "overview-limit",
        "overview-limit-user@example.com",
        "password1234"
    );
    let other_token = register_user!(
        app,
        "overview-other",
        "overview-other-user@example.com",
        "password1234"
    );
    let user_id = user_id_by_username(&state_for_insert, "overview-limit").await;
    let other_user_id = user_id_by_username(&state_for_insert, "overview-other").await;
    let base = chrono::DateTime::parse_from_rfc3339("2035-03-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let mut inserted_ids = Vec::new();
    for index in 0..7 {
        let id = insert_account_audit_entry(
            &state_for_insert,
            &clock,
            user_id,
            audit::AuditAction::MinecraftTextureBind,
            audit::AuditEntityType::MinecraftProfile,
            30_000 + index,
            &format!("OverviewProfile{index}"),
            base + Duration::seconds(index),
        )
        .await;
        inserted_ids.push(id);
    }
    let other_user_latest_id = insert_account_audit_entry(
        &state_for_insert,
        &clock,
        other_user_id,
        audit::AuditAction::MinecraftTextureBind,
        audit::AuditEntityType::MinecraftProfile,
        39_999,
        "OtherUserLatest",
        base + Duration::minutes(10),
    )
    .await;

    let req = crate::common::request::get()
        .uri("/api/v1/account/overview")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let item_ids = body["data"]["recent_activity"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect::<Vec<_>>();
    let expected_ids = inserted_ids
        .iter()
        .rev()
        .take(5)
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(item_ids, expected_ids);
    assert!(
        !item_ids.contains(&other_user_latest_id),
        "overview must not leak newer activity from another user"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/account/overview")
        .insert_header(common::bearer_header(other_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let other_items = body["data"]["recent_activity"].as_array().unwrap();
    assert!(
        other_items
            .iter()
            .any(|item| item["id"] == other_user_latest_id),
        "other user should still see their own activity"
    );
}

#[actix_web::test]
async fn admin_can_list_filter_and_page_audit_logs() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let _login_token = login_user!(app, "admin", "password1234");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/admin/config/{}", BRANDING_TITLE.key()))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({
            "value": "Audit Test Title"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=50")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;

    let items = body["data"]["items"]
        .as_array()
        .expect("audit log items should be an array");
    assert!(body["data"]["total"].as_u64().unwrap() >= 3);
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());

    let setup = find_action(items, "system_setup");
    assert_eq!(setup["entity_type"], "user");
    assert_eq!(setup["entity_name"], "admin");
    assert_eq!(setup["user"]["username"], "admin");

    let login = find_action(items, "user_login");
    assert_eq!(login["entity_type"], "auth_session");
    assert_eq!(login["entity_name"], "admin");
    assert_eq!(login["presentation"]["summary"]["code"], "user_login");
    assert_eq!(login["presentation"]["target"]["code"], "auth_session");
    assert_eq!(
        login["presentation"]["detail"]["code"],
        "user_login_identifier"
    );
    assert_eq!(
        login["presentation"]["detail"]["params"]["identifier"],
        "admin"
    );
    let login_details: Value = serde_json::from_str(login["details"].as_str().unwrap()).unwrap();
    assert_eq!(login_details["identifier"], "admin");

    let config = find_action(items, "config_update");
    assert_eq!(config["entity_type"], "system_config");
    assert_eq!(config["entity_name"], BRANDING_TITLE.key());
    assert_eq!(config["presentation"]["summary"]["code"], "config_update");
    assert_eq!(
        config["presentation"]["summary"]["params"]["key"],
        BRANDING_TITLE.key()
    );
    assert_eq!(
        config["presentation"]["detail"]["code"],
        "config_value_updated"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?action=config_update&limit=1")
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["action"], "config_update");
    assert_eq!(
        body["data"]["items"][0]["entity_name"],
        BRANDING_TITLE.key()
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=9999")
        .insert_header(common::bearer_header(token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 200);
}

/// The listing reads its filters and its cursor from one query string, as two queries.
#[actix_web::test]
async fn admin_audit_logs_page_with_the_cursor_and_the_filters_together() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);
    for value in ["First Title", "Second Title"] {
        let req = crate::common::request::put()
            .uri(&format!("/api/v1/admin/config/{}", BRANDING_TITLE.key()))
            .insert_header(common::bearer_header(&token))
            .set_json(serde_json::json!({ "value": value }))
            .to_request();
        assert_eq!(test::call_service(&app, req).await.status(), 200);
    }

    let page = |query: String| {
        crate::common::request::get()
            .uri(&format!(
                "/api/v1/admin/audit-logs?action=config_update&limit=1{query}"
            ))
            .insert_header(common::bearer_header(&token))
            .to_request()
    };
    let body: Value =
        test::read_body_json(test::call_service(&app, page(String::new())).await).await;
    assert_eq!(body["data"]["total"], 2);
    let first = body["data"]["items"][0]["id"].as_i64().unwrap();
    let cursor = &body["data"]["next_cursor"];
    let query = format!(
        "&after_created_at={}&after_id={}",
        cursor["value"].as_str().unwrap().replace('+', "%2B"),
        cursor["id"].as_i64().unwrap()
    );

    let body: Value = test::read_body_json(test::call_service(&app, page(query)).await).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "the second page holds the other update");
    assert_eq!(
        items[0]["action"], "config_update",
        "the filter still applies"
    );
    assert_ne!(items[0]["id"].as_i64().unwrap(), first);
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
