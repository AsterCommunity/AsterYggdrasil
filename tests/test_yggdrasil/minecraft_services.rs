#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{YggLogin, common, setup_yggdrasil};
use actix_web::{http::header, test};
use serde_json::Value;

#[actix_web::test]
async fn minecraft_services_profile_key_certificate_uses_yggdrasil_bearer_token() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let _profile_id = create_profile!(app, &access, "CertUser");
    let login = ygg_login!(app, "admin@example.com", "cert-client");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;

    assert!(
        body["keyPair"]["privateKey"]
            .as_str()
            .unwrap()
            .starts_with("-----BEGIN RSA PRIVATE KEY-----")
    );
    assert!(
        body["keyPair"]["publicKey"]
            .as_str()
            .unwrap()
            .starts_with("-----BEGIN RSA PUBLIC KEY-----")
    );
    assert_eq!(body["publicKeySignature"], "AA==");
    assert_eq!(body["publicKeySignatureV2"], "AA==");
    assert!(chrono::DateTime::parse_from_rfc3339(body["expiresAt"].as_str().unwrap()).is_ok());
    assert!(chrono::DateTime::parse_from_rfc3339(body["refreshedAfter"].as_str().unwrap()).is_ok());

    let expires_at =
        chrono::DateTime::parse_from_rfc3339(body["expiresAt"].as_str().unwrap()).unwrap();
    let refreshed_after =
        chrono::DateTime::parse_from_rfc3339(body["refreshedAfter"].as_str().unwrap()).unwrap();
    assert!(
        expires_at > refreshed_after,
        "profile key certificate must expire after its refresh time"
    );
}

#[actix_web::test]
async fn minecraft_services_profile_key_certificate_rejects_missing_unselected_or_invalid_token() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let first_profile_id = create_profile!(app, &access, "CertFirst");
    let _second_profile_id = create_profile!(app, &access, "CertSecond");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["path"], "/player/certificates");

    let login = ygg_login!(app, "admin@example.com", "cert-unselected-client");
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["path"], "/player/certificates");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .insert_header(("Authorization", "Bearer not-a-token"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["path"], "/player/certificates");

    let selected_login = ygg_login_selected!(
        app,
        "cert-selected-client",
        first_profile_id.as_str(),
        "CertFirst"
    );
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .insert_header((
            "Authorization",
            format!("Bearer {}", selected_login.access_token),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn minecraft_services_profile_key_certificate_rejects_revoked_and_wrong_method_requests() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let _profile_id = create_profile!(app, &access, "CertRevoked");
    let login = ygg_login!(app, "admin@example.com", "cert-revoked-client");
    let access_token = login.access_token;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .insert_header(("Authorization", format!("Bearer {access_token}")))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .set_json(serde_json::json!({
            "accessToken": access_token,
            "clientToken": "cert-revoked-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/minecraftservices/player/certificates")
        .insert_header(("Authorization", format!("Bearer {access_token}")))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["path"], "/player/certificates");
}

#[actix_web::test]
async fn minecraft_services_anti_feature_policy_endpoints_are_served() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let _access = setup_admin!(app);
    let login = ygg_login!(app, "admin@example.com", "policy-client");
    let authorization = format!("Bearer {}", login.access_token);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/minecraftservices/privileges")
        .insert_header(("Authorization", authorization.as_str()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["privileges"]["onlineChat"]["enabled"], true);
    assert_eq!(body["privileges"]["multiplayerServer"]["enabled"], true);
    assert_eq!(body["privileges"]["multiplayerRealms"]["enabled"], true);
    assert_eq!(body["privileges"]["telemetry"]["enabled"], true);
    assert_eq!(body["privileges"]["optionalTelemetry"]["enabled"], true);
    assert!(
        body.get("profanityFilterPreferences").is_none(),
        "privileges endpoint should not include player attributes fields"
    );

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/minecraftservices/player/attributes")
        .insert_header(("Authorization", authorization.as_str()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["profanityFilterPreferences"]["profanityFilterOn"],
        false
    );
    assert_eq!(body["privileges"]["onlineChat"]["enabled"], true);
    assert_eq!(body["privileges"]["multiplayerServer"]["enabled"], true);
    assert_eq!(body["privileges"]["multiplayerRealms"]["enabled"], true);
    assert_eq!(body["privileges"]["telemetry"]["enabled"], true);
    assert_eq!(body["privileges"]["optionalTelemetry"]["enabled"], true);
    assert_eq!(body["friendsPreferences"]["friends"], "DISABLED");
    assert_eq!(body["friendsPreferences"]["acceptInvites"], "DISABLED");
    assert_eq!(body["chatPreferences"]["textCommunication"], "ENABLED");
    assert_eq!(body["banStatus"]["bannedScopes"], serde_json::json!({}));

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/minecraftservices/privacy/blocklist")
        .insert_header(("Authorization", authorization.as_str()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["blockedProfiles"], serde_json::json!([]));

    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/sessionserver/blockedservers",
        "/blockedservers"
    );
}

#[actix_web::test]
async fn minecraft_services_anti_feature_policy_requires_valid_bearer_token() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let _access = setup_admin!(app);
    let login = ygg_login!(app, "admin@example.com", "policy-revoked-client");
    let revoked_token = login.access_token;

    for (uri, path) in [
        ("/api/yggdrasil/minecraftservices/privileges", "/privileges"),
        (
            "/api/yggdrasil/minecraftservices/player/attributes",
            "/player/attributes",
        ),
        (
            "/api/yggdrasil/minecraftservices/privacy/blocklist",
            "/privacy/blocklist",
        ),
    ] {
        let req = crate::common::request::get().uri(uri).to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 401, "missing token should fail: {uri}");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["path"], path);

        let req = crate::common::request::get()
            .uri(uri)
            .insert_header(("Authorization", "Bearer not-a-token"))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 401, "invalid token should fail: {uri}");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["path"], path);
    }

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .set_json(serde_json::json!({
            "accessToken": revoked_token,
            "clientToken": "policy-revoked-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    for (uri, path) in [
        ("/api/yggdrasil/minecraftservices/privileges", "/privileges"),
        (
            "/api/yggdrasil/minecraftservices/player/attributes",
            "/player/attributes",
        ),
        (
            "/api/yggdrasil/minecraftservices/privacy/blocklist",
            "/privacy/blocklist",
        ),
    ] {
        let req = crate::common::request::get()
            .uri(uri)
            .insert_header(("Authorization", format!("Bearer {revoked_token}")))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 401, "revoked token should fail: {uri}");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["path"], path);
    }
}

#[actix_web::test]
async fn minecraft_services_anti_feature_policy_wrong_methods_are_not_routed() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    for uri in [
        "/api/yggdrasil/minecraftservices/privileges",
        "/api/yggdrasil/minecraftservices/player/attributes",
        "/api/yggdrasil/minecraftservices/privacy/blocklist",
        "/api/yggdrasil/sessionserver/blockedservers",
    ] {
        let req = crate::common::request::post().uri(uri).to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 404, "wrong method should not route: {uri}");
    }
}
