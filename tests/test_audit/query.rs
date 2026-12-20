//! Audit log query, filtering and account overview endpoints.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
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
