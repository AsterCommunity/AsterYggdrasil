#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{
    YggLogin, assert_default_skin_textures, assert_ygg_error, common, decode_textures_property,
    setup_yggdrasil, setup_yggdrasil_with_memory_cache,
};
use actix_web::test;
use serde_json::Value;
use std::sync::Arc;

#[actix_web::test]
async fn yggdrasil_join_has_joined_and_profile_query_use_cache_session() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "JoinUser" }))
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
            "clientToken": "join-client",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let auth_body: Value = test::read_body_json(resp).await;
    let ygg_access = auth_body["accessToken"].as_str().unwrap().to_string();
    assert_eq!(auth_body["selectedProfile"]["id"], profile_id);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("127.0.0.1:23456".parse().unwrap())
        .set_json(serde_json::json!({
            "accessToken": ygg_access,
            "selectedProfile": profile_id,
            "serverId": "server-hash"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=JoinUser&serverId=server-hash")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let joined_body: Value = test::read_body_json(resp).await;
    assert_eq!(joined_body["id"], profile_id);
    assert_eq!(joined_body["name"], "JoinUser");
    let joined_textures = decode_textures_property(&joined_body);
    assert_default_skin_textures(&joined_textures, &profile_id, "JoinUser");
    let uploadable_property = joined_body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "uploadableTextures")
        .expect("uploadableTextures property should exist");
    assert!(
        uploadable_property["signature"]
            .as_str()
            .is_some_and(|signature| !signature.is_empty())
    );

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=JoinUser&serverId=server-hash&ip=127.0.0.1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=JoinUser&serverId=server-hash&ip=127.0.0.2")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=JoinUser&serverId=missing")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=false"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    assert_eq!(profile_body["id"], profile_id);
    let default_textures = decode_textures_property(&profile_body);
    let default_skin_hash =
        assert_default_skin_textures(&default_textures, &profile_id, "JoinUser");
    assert!(
        profile_body["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|property| property["name"] == "uploadableTextures"
                && property["value"] == "skin,cape")
    );
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{default_skin_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
}

#[actix_web::test]
async fn yggdrasil_join_records_forwarded_ip_from_trusted_proxy() {
    let mut state = setup_yggdrasil_with_memory_cache().await;
    let mut config = state.config.as_ref().clone();
    config.network_trust.trusted_proxies =
        aster_forge_utils::net::TrustedProxies::parse(&["10.0.0.0/8"]).unwrap();
    state.config = Arc::new(config);

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "ProxyJoin");
    let login = ygg_login!(app, "admin@example.com", "trusted-proxy-join-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("10.0.0.5:23456".parse().unwrap())
        .insert_header(("X-Forwarded-For", "203.0.113.10, 198.51.100.2"))
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "trusted-proxy-server-hash"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // Forge walks X-Forwarded-For right to left and skips trusted hops, so the
    // join session records the last untrusted hop (198.51.100.2), not the
    // spoofable leftmost entry.
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ProxyJoin&serverId=trusted-proxy-server-hash&ip=198.51.100.2")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ProxyJoin&serverId=trusted-proxy-server-hash&ip=203.0.113.10")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ProxyJoin&serverId=trusted-proxy-server-hash&ip=10.0.0.5")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn yggdrasil_join_ignores_forwarded_ip_from_untrusted_peer() {
    let mut state = setup_yggdrasil_with_memory_cache().await;
    let mut config = state.config.as_ref().clone();
    config.network_trust.trusted_proxies =
        aster_forge_utils::net::TrustedProxies::parse(&["10.0.0.0/8"]).unwrap();
    state.config = Arc::new(config);

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "UntrustedJoin");
    let login = ygg_login!(app, "admin@example.com", "untrusted-proxy-join-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("198.51.100.50:23456".parse().unwrap())
        .insert_header(("X-Forwarded-For", "203.0.113.10, 198.51.100.2"))
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "untrusted-proxy-server-hash"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=UntrustedJoin&serverId=untrusted-proxy-server-hash&ip=203.0.113.10")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=UntrustedJoin&serverId=untrusted-proxy-server-hash&ip=198.51.100.50")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn yggdrasil_profile_lookup_batch_and_session_edges_follow_protocol_statuses() {
    let state = common::setup_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile = create_profile!(app, &access, "BatchUser");
    let login = ygg_login!(app, "admin@example.com", "batch-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["BatchUser", "MissingUser"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], profile);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["BatchUser", "bad-name"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 400, "IllegalArgumentException", "Invalid request").await;

    let too_many = (0..101).map(|idx| format!("User{idx}")).collect::<Vec<_>>();
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(&too_many)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Too many profile names requested",
    )
    .await;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/profile/00000000000000000000000000000000")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/profile/not-a-uuid")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": "not-a-uuid",
            "serverId": "bad-selected-profile"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "uuid must be a 32-character unsigned hexadecimal UUID",
    )
    .await;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=bad-name&serverId=server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "profile name must be 3-16 ASCII letters",
    )
    .await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("127.0.0.1:22222".parse().unwrap())
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile,
            "serverId": "ip-sensitive"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=BatchUser&serverId=ip-sensitive&ip=203.0.113.9")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .set_json(serde_json::json!({
            "accessToken": "unknown-but-non-blank",
            "clientToken": "anything"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn yggdrasil_join_works_when_cache_disabled_because_memory_fallback_is_used() {
    let state = setup_yggdrasil().await;
    assert_eq!(state.cache.backend_name(), "memory");
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile = create_profile!(app, &access, "CacheUser");
    let login = ygg_login!(app, "admin@example.com", "cache-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile,
            "serverId": "cache-fallback"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(
            "/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=CacheUser&serverId=cache-fallback",
        )
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}
