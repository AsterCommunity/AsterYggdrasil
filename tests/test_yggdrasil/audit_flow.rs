#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{audit_entry, common};
use actix_web::test;
use aster_yggdrasil::services::ops::audit;
use serde_json::Value;

#[actix_web::test]
async fn yggdrasil_actions_write_audit_entries_with_presentation() {
    let state = common::setup_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AuditMc" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let profile_id = profile_body["data"]["id"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234",
            "clientToken": "audit-client",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let auth_body: Value = test::read_body_json(resp).await;
    let ygg_access = auth_body["accessToken"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": ygg_access,
            "clientToken": "audit-client",
            "requestUser": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let refresh_body: Value = test::read_body_json(resp).await;
    let refreshed_access = refresh_body["accessToken"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("127.0.0.1:23456".parse().unwrap())
        .set_json(serde_json::json!({
            "accessToken": refreshed_access,
            "selectedProfile": profile_id,
            "serverId": "audit-server"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .insert_header(("User-Agent", "audit-invalidate-agent"))
        .set_json(serde_json::json!({
            "accessToken": refreshed_access,
            "clientToken": "audit-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }

    let profile_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileCreate).await;
    assert_eq!(
        profile_entry.entity_type,
        audit::AuditEntityType::MinecraftProfile
    );
    assert_eq!(profile_entry.entity_name.as_deref(), Some("AuditMc"));
    let details: Value = serde_json::from_str(profile_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["profile_name"], "AuditMc");

    let auth_entry = audit_entry(&state, audit::AuditAction::YggdrasilAuthenticate).await;
    assert_eq!(
        auth_entry.entity_type,
        audit::AuditEntityType::YggdrasilToken
    );
    let details: Value = serde_json::from_str(auth_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["identifier"], "admin@example.com");
    assert_eq!(details["selected_profile_uuid"], profile_id);

    let refresh_entry = audit_entry(&state, audit::AuditAction::YggdrasilRefreshToken).await;
    assert_eq!(
        refresh_entry.entity_type,
        audit::AuditEntityType::YggdrasilToken
    );
    let details: Value = serde_json::from_str(refresh_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["profile_name"], "AuditMc");

    let join_entry = audit_entry(&state, audit::AuditAction::YggdrasilJoinServer).await;
    assert_eq!(
        join_entry.entity_type,
        audit::AuditEntityType::YggdrasilSession
    );
    let details: Value = serde_json::from_str(join_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["profile_name"], "AuditMc");
    assert!(details["server_id_hash"].as_str().unwrap().len() >= 32);

    let invalidate_entry = audit_entry(&state, audit::AuditAction::YggdrasilInvalidateToken).await;
    assert_eq!(
        invalidate_entry.entity_type,
        audit::AuditEntityType::YggdrasilToken
    );
    // The revocation audit carries the caller's address and user agent
    // (review 2026-12-20 m6).
    assert_eq!(
        invalidate_entry.ip_address.as_deref(),
        Some("198.51.100.20")
    );
    assert_eq!(
        invalidate_entry.user_agent.as_deref(),
        Some("audit-invalidate-agent")
    );
    let details: Value =
        serde_json::from_str(invalidate_entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["profile_name"], "AuditMc");

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=50")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    let join = items
        .iter()
        .find(|item| item["action"] == "yggdrasil_join_server")
        .expect("join audit entry should be listed");
    assert_eq!(
        join["presentation"]["detail"]["code"],
        "yggdrasil_joined_server"
    );
    assert_eq!(join["presentation"]["target"]["code"], "yggdrasil_session");

    for (action, detail_code, target_code) in [
        (
            "minecraft_profile_create",
            "minecraft_profile_created",
            "minecraft_profile",
        ),
        (
            "yggdrasil_authenticate",
            "yggdrasil_authenticated",
            "yggdrasil_token",
        ),
        (
            "yggdrasil_refresh_token",
            "yggdrasil_token_refreshed",
            "yggdrasil_token",
        ),
        (
            "yggdrasil_invalidate_token",
            "yggdrasil_token_invalidated",
            "yggdrasil_token",
        ),
        (
            "yggdrasil_join_server",
            "yggdrasil_joined_server",
            "yggdrasil_session",
        ),
    ] {
        let item = items
            .iter()
            .find(|item| item["action"] == action)
            .unwrap_or_else(|| panic!("{action} audit entry should be listed"));
        assert_eq!(item["presentation"]["detail"]["code"], detail_code);
        assert_eq!(item["presentation"]["target"]["code"], target_code);
    }
}
