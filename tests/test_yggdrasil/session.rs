#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::common::accounts::{launcher_token_live, live_launcher_sessions};
use crate::common::row_locks::{DEADLINE, extra_connection, until_waiting};
use crate::{
    YggLogin, assert_ygg_error, audit_entry, common, setup_yggdrasil,
    setup_yggdrasil_with_memory_cache,
};
use actix_web::test;
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil::config::yggdrasil::YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN;
use aster_yggdrasil::db::repository::yggdrasil_session_repo;
use aster_yggdrasil::services::ops::audit;
use aster_yggdrasil::services::yggdrasil::session_flow;
use aster_yggdrasil_protocol::YggdrasilRefreshReq;
use sea_orm::DbBackend;
use serde_json::Value;
use tokio::sync::oneshot;
use tokio::time::timeout;

#[actix_web::test]
async fn yggdrasil_authenticate_validate_refresh_and_invalidate_flow() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AsterPlayer" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    assert_eq!(profile_body["data"]["name"], "AsterPlayer");
    let profile_id = profile_body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(profile_id.len(), 32);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234",
            "clientToken": "launcher-client",
            "requestUser": true,
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let auth_body: Value = test::read_body_json(resp).await;
    assert_eq!(auth_body["clientToken"], "launcher-client");
    assert_eq!(auth_body["selectedProfile"]["id"], profile_id);
    assert_eq!(auth_body["selectedProfile"]["name"], "AsterPlayer");
    assert_eq!(auth_body["availableProfiles"].as_array().unwrap().len(), 1);
    let user_id = auth_body["user"]["id"].as_str().unwrap();
    assert_unsigned_uuid(user_id);
    assert_ne!(user_id, "1");
    let ygg_access = auth_body["accessToken"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": ygg_access,
            "clientToken": "launcher-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": ygg_access,
            "clientToken": "launcher-client",
            "requestUser": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let refresh_body: Value = test::read_body_json(resp).await;
    assert_eq!(refresh_body["clientToken"], "launcher-client");
    assert_eq!(refresh_body["selectedProfile"]["id"], profile_id);
    assert_eq!(refresh_body["user"]["id"], user_id);
    let refreshed_access = refresh_body["accessToken"].as_str().unwrap().to_string();
    assert_ne!(refreshed_access, ygg_access);

    assert!(
        !launcher_token_live(&state, &ygg_access).await,
        "refresh should revoke the old token in the same transaction that creates the replacement"
    );
    assert!(
        launcher_token_live(&state, &refreshed_access).await,
        "refreshed token should be the active replacement"
    );
    assert_eq!(live_launcher_sessions(&state, "admin").await, 1);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": ygg_access,
            "clientToken": "launcher-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let error_body: Value = test::read_body_json(resp).await;
    assert_eq!(error_body["error"], "ForbiddenOperationException");
    assert_eq!(error_body["errorMessage"], "Invalid token.");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .set_json(serde_json::json!({
            "accessToken": refreshed_access,
            "clientToken": "ignored-by-spec"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn yggdrasil_token_cache_invalidates_after_single_token_revoke() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let _profile_id = create_profile!(app, &access, "TokenCacheRevoke");
    let login = ygg_login!(app, "admin@example.com", "token-cache-revoke-client");

    validate_ygg_token_status!(app, &login.access_token, "token-cache-revoke-client", 204);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "token-cache-revoke-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    validate_ygg_token_status!(app, &login.access_token, "token-cache-revoke-client", 403);
}

#[actix_web::test]
async fn yggdrasil_token_cache_invalidates_after_refresh_replaces_token() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let _access = setup_admin!(app);
    let login = ygg_login!(app, "admin@example.com", "token-cache-refresh-client");

    validate_ygg_token_status!(app, &login.access_token, "token-cache-refresh-client", 204);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "token-cache-refresh-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let refreshed_access = body["accessToken"].as_str().unwrap().to_string();
    assert_ne!(refreshed_access, login.access_token);

    validate_ygg_token_status!(app, &login.access_token, "token-cache-refresh-client", 403);
    validate_ygg_token_status!(app, &refreshed_access, "token-cache-refresh-client", 204);
}

#[actix_web::test]
async fn yggdrasil_refresh_precondition_failure_keeps_original_token_valid() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "RefreshBounded");
    let login = ygg_login!(app, "admin@example.com", "refresh-precondition-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "refresh-precondition-client",
            "selectedProfile": {
                "id": profile_id,
                "name": "RefreshBounded"
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Access token already has a profile assigned",
    )
    .await;

    validate_ygg_token_status!(app, &login.access_token, "refresh-precondition-client", 204);
    assert_eq!(live_launcher_sessions(&state, "admin").await, 1);
}

#[actix_web::test]
async fn yggdrasil_refresh_old_token_cannot_be_reused_after_success() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let _profile_id = create_profile!(app, &access, "RefreshReplay");
    let login = ygg_login!(app, "admin@example.com", "refresh-replay-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "refresh-replay-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let refreshed_access = body["accessToken"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "refresh-replay-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    validate_ygg_token_status!(app, &refreshed_access, "refresh-replay-client", 204);
    assert_eq!(live_launcher_sessions(&state, "admin").await, 1);
}

/// Two concurrent refreshes of one accessToken resolve deterministically:
/// an outside holder keeps the session's extras row, so the first refresh
/// parks on it mid transaction - after it has taken the account lock and
/// replaced the bearer token - and the second queues behind the account
/// lock. When the holder releases, the first refresh commits and wins; the
/// second's token no longer matches, so exactly one refresh succeeds and the
/// replay gets the protocol's invalid token. Row locks need PostgreSQL or
/// MySQL; on SQLite the sequential replay test above carries the ordering.
#[actix_web::test]
async fn yggdrasil_concurrent_refreshes_of_one_token_deterministically_win_and_lose() {
    let state = setup_yggdrasil().await;
    if state.writer_db().get_database_backend() == DbBackend::Sqlite {
        return;
    }
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let _profile_id = create_profile!(app, &access, "RefreshRace");
    let login = ygg_login!(app, "admin@example.com", "refresh-race-client");
    let sid = crate::common::accounts::launcher_session_extras(&state, &login.access_token)
        .await
        .session_id;

    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    // The second refresh runs on a peer instance: the winner's transaction
    // holds the state's writer connection while it parks, so racing on the
    // same pool would starve the loser before it ever reaches the row lock.
    let peer = common::connect_peer_instance(&common::row_locks::database_url(&state)).await;

    let (locked, is_locked) = oneshot::channel();
    let (release, released) = oneshot::channel::<()>();
    let holder_task = tokio::spawn({
        let sid = sid.clone();
        async move {
            with_transaction(
                &holder,
                async move |txn| -> aster_yggdrasil::errors::Result<()> {
                    let Some(_row_lock) =
                        yggdrasil_session_repo::lock_by_session_id(txn, &sid).await?
                    else {
                        panic!("the launcher session has its extras row");
                    };
                    locked.send(()).expect("the test waits for the lock");
                    released.await.expect("the test releases the extras row");
                    Ok(())
                },
            )
            .await
            .expect("the holder transaction should commit");
        }
    });
    timeout(DEADLINE, is_locked)
        .await
        .expect("the holder should lock the extras row in time")
        .expect("the holder reports the lock");

    // HttpRequest is not Send, so the two racing refreshes run on a LocalSet
    // while the lock probes (Send) drive their progress between steps. The
    // second call runs on the peer instance.
    let refresh_once = |state: aster_yggdrasil::runtime::AppState| {
        let body = YggdrasilRefreshReq {
            access_token: login.access_token.clone(),
            client_token: Some("refresh-race-client".to_owned()),
            request_user: false,
            selected_profile: None,
        };
        async move {
            let req = test::TestRequest::default().to_http_request();
            session_flow::refresh(&state, body, &req).await
        }
    };
    let (winner, loser) = tokio::task::LocalSet::new()
        .run_until(async {
            let first = tokio::task::spawn_local(refresh_once(state.clone()));
            until_waiting(&probe, 1).await;
            let second = tokio::task::spawn_local(refresh_once(peer));
            until_waiting(&probe, 2).await;
            release.send(()).expect("the holder waits for release");
            let winner = first
                .await
                .expect("the first refresh task should not panic")
                .expect("the first refresh wins the race");
            let loser = second
                .await
                .expect("the second refresh task should not panic")
                .expect_err("the replayed refresh must lose the race");
            (winner, loser)
        })
        .await;
    assert_eq!(loser.protocol_error_name(), "ForbiddenOperationException");
    assert_eq!(loser.protocol_message(), "Invalid token.");
    timeout(DEADLINE, holder_task)
        .await
        .expect("the holder should finish in time")
        .expect("the holder task should not panic");

    assert_ne!(winner.access_token, login.access_token);
    assert!(
        !launcher_token_live(&state, &login.access_token).await,
        "the raced-away token is revoked by the winning refresh"
    );
    assert!(
        launcher_token_live(&state, &winner.access_token).await,
        "the winner's replacement is the one live token"
    );
    assert_eq!(live_launcher_sessions(&state, "admin").await, 1);
}

#[actix_web::test]
async fn yggdrasil_refresh_with_single_active_token_limit_keeps_replacement_valid() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let _profile_id = create_profile!(app, &access, "RefreshLimit");
    common::store_setting(
        &state,
        aster_yggdrasil::config::yggdrasil::YGGDRASIL_MAX_ACTIVE_TOKENS.key(),
        "1",
    )
    .await;
    let login = ygg_login!(app, "admin@example.com", "refresh-single-limit-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "refresh-single-limit-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let refreshed_access = body["accessToken"].as_str().unwrap().to_string();

    validate_ygg_token_status!(app, &login.access_token, "refresh-single-limit-client", 403);
    validate_ygg_token_status!(app, &refreshed_access, "refresh-single-limit-client", 204);
    assert_eq!(live_launcher_sessions(&state, "admin").await, 1);
}

#[actix_web::test]
async fn yggdrasil_profile_name_login_is_controlled_by_runtime_config() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/me/minecraft-profiles")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "ConfigUser" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.non_email_login"], true);
    assert_eq!(metadata["meta"]["feature.enable_profile_key"], true);
    assert_eq!(
        metadata["meta"]["feature.enable_mojang_anti_features"],
        true
    );
    assert_eq!(metadata["meta"]["feature.username_check"], true);
    assert_eq!(metadata["meta"]["links"]["homepage"], "http://localhost/");
    assert_eq!(
        metadata["meta"]["links"]["register"],
        "http://localhost/app/register"
    );
    assert!(
        metadata["meta"].get("feature").is_none(),
        "authlib-injector expects dotted feature keys in meta, not nested feature objects"
    );
    assert!(
        metadata["skinDomains"]
            .as_array()
            .unwrap()
            .iter()
            .any(|domain| domain == ".minecraft.net")
    );
    assert!(
        metadata["skinDomains"]
            .as_array()
            .unwrap()
            .iter()
            .any(|domain| domain == ".mojang.com")
    );
    assert!(
        metadata["skinDomains"]
            .as_array()
            .unwrap()
            .iter()
            .any(|domain| domain == "localhost")
    );

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "ConfigUser",
            "password": "password1234",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["selectedProfile"]["name"], "ConfigUser");

    common::store_setting(&state, YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN.key(), "false").await;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.non_email_login"], false);
    assert_eq!(metadata["meta"]["feature.username_check"], true);
    assert!(
        metadata["meta"].get("feature").is_none(),
        "authlib-injector expects dotted feature keys in meta, not nested feature objects"
    );

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "ConfigUser",
            "password": "password1234",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
}

#[actix_web::test]
async fn yggdrasil_authenticate_handles_no_profiles_and_multiple_profile_selection() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["availableProfiles"].as_array().unwrap().len(), 0);
    assert!(body.get("selectedProfile").is_none());
    let unselected_access = body["accessToken"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": unselected_access,
            "selectedProfile": "00000000000000000000000000000000",
            "serverId": "no-selected-profile"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let first = create_profile!(app, &access, "MultiOne");
    let second = create_profile!(app, &access, "MultiTwo");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234",
            "clientToken": "multi-client",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["availableProfiles"].as_array().unwrap().len(), 2);
    assert!(body.get("selectedProfile").is_none());
    let access_token = body["accessToken"].as_str().unwrap().to_string();

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": access_token,
            "clientToken": "multi-client",
            "selectedProfile": {
                "id": second,
                "name": "MultiTwo"
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["selectedProfile"]["id"], second);
    assert_ne!(body["selectedProfile"]["id"], first);
}

#[actix_web::test]
async fn yggdrasil_rejects_invalid_credentials_agent_client_token_and_bad_profile_selection() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile = create_profile!(app, &access, "RejectUser");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "wrong-password",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        403,
        "ForbiddenOperationException",
        "Invalid credentials",
    )
    .await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234",
            "agent": { "name": "NotMinecraft", "version": 1 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "agent name must be Minecraft",
    )
    .await;

    let login = ygg_login!(app, "admin@example.com", "reject-client");
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "wrong-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "reject-client",
            "selectedProfile": {
                "id": profile,
                "name": "bad-name"
            }
        }))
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
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "reject-client",
            "selectedProfile": {
                "id": profile,
                "name": "RejectUser"
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Access token already has a profile assigned",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_signout_revokes_all_tokens_and_records_audit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let _profile = create_profile!(app, &access, "SignoutUser");

    let first = ygg_login!(app, "admin@example.com", "signout-one");
    let second = ygg_login!(app, "admin@example.com", "signout-two");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/signout")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("User-Agent", "signout-audit-agent"))
        .set_json(serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    for (token, client) in [
        (first.access_token, "signout-one"),
        (second.access_token, "signout-two"),
    ] {
        let req = crate::common::request::post()
            .uri("/api/yggdrasil/authserver/validate")
            .set_json(serde_json::json!({
                "accessToken": token,
                "clientToken": client
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 403);
    }

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let entry = audit_entry(&state, audit::AuditAction::YggdrasilSignout).await;
    assert_eq!(entry.entity_type, audit::AuditEntityType::User);
    // The revocation audit carries the request's peer address and user agent
    // (review 2026-12-20 m6); this test's signout request pins 127.0.0.1.
    assert_eq!(entry.ip_address.as_deref(), Some("127.0.0.1"));
    assert_eq!(entry.user_agent.as_deref(), Some("signout-audit-agent"));
    let details: Value = serde_json::from_str(entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["identifier"], "admin@example.com");
}

#[actix_web::test]
async fn yggdrasil_signout_accepts_profile_name_when_profile_name_login_is_enabled() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let _profile = create_profile!(app, &access, "SignoutProfile");

    let first = ygg_login!(app, "admin@example.com", "signout-profile-one");
    let second = ygg_login!(app, "admin@example.com", "signout-profile-two");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/signout")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .insert_header(("User-Agent", "signout-profile-agent"))
        .set_json(serde_json::json!({
            "username": "SignoutProfile",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    for (token, client) in [
        (first.access_token, "signout-profile-one"),
        (second.access_token, "signout-profile-two"),
    ] {
        let req = crate::common::request::post()
            .uri("/api/yggdrasil/authserver/validate")
            .set_json(serde_json::json!({
                "accessToken": token,
                "clientToken": client
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 403);
    }

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let entry = audit_entry(&state, audit::AuditAction::YggdrasilSignout).await;
    // This request's peer address and user agent are the ones the audit
    // entry must carry.
    assert_eq!(entry.ip_address.as_deref(), Some("127.0.0.1"));
    assert_eq!(entry.user_agent.as_deref(), Some("signout-profile-agent"));
    let details: Value = serde_json::from_str(entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["identifier"], "SignoutProfile");
}

#[actix_web::test]
async fn yggdrasil_tokens_are_hashed_and_pruned_by_runtime_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let _profile = create_profile!(app, &access, "TokenUser");

    common::store_setting(
        &state,
        aster_yggdrasil::config::yggdrasil::YGGDRASIL_MAX_ACTIVE_TOKENS.key(),
        "2",
    )
    .await;

    let first = ygg_login!(app, "admin@example.com", "token-one");
    let _second = ygg_login!(app, "admin@example.com", "token-two");
    let third = ygg_login!(app, "admin@example.com", "token-three");

    assert_eq!(live_launcher_sessions(&state, "admin").await, 2);
    assert!(
        !launcher_token_live(&state, &first.access_token).await,
        "the oldest token is pruned past the limit"
    );
    assert!(launcher_token_live(&state, &third.access_token).await);
}

fn assert_unsigned_uuid(value: &str) {
    assert_eq!(value.len(), 32);
    assert!(
        value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "expected unsigned UUID hex string, got {value:?}"
    );
}
