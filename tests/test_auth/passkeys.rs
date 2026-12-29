//! Passkey registration, sign-in and policy flows.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn auth_passkey_login_start_rejects_missing_public_site_url_with_config_error() {
    let state = common::setup_with_memory_cache().await;
    let app = create_test_app!(state);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::ConfigPublicSiteUrlRequired.as_str()
    );
}

/// Starting a passkey sign-in sets no cookie: a request that names no source passes, one from
/// another site is refused.
#[actix_web::test]
async fn auth_passkey_login_start_refuses_only_a_foreign_source() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state);

    for (origin, status) in [(None, 200), (Some("https://evil.example"), 403)] {
        let mut req = crate::common::request::post()
            .uri("/api/v1/auth/passkeys/login/start")
            .set_json(serde_json::json!({ "conditional": true }));
        if let Some(origin) = origin {
            req = req.insert_header(("Origin", origin));
        }
        let resp = test::call_service(&app, req.to_request()).await;
        assert_eq!(resp.status(), status, "{origin:?}");
        if status == 403 {
            let body: Value = test::read_body_json(resp).await;
            assert_eq!(
                body["code"],
                AsterErrorCode::AuthRequestSourceUntrusted.as_str()
            );
        }
    }
}

#[actix_web::test]
async fn auth_passkey_login_start_rejects_insecure_public_site_url_with_config_error() {
    let state = common::setup_with_memory_cache().await;
    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::site_url::PUBLIC_SITE_URL.key(),
        r#"["http://example.com"]"#,
    );
    let app = create_test_app!(state);

    // From a page of the configured site, so only its insecure URL is refused.
    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Host", "example.com"))
        .insert_header(("Origin", "http://example.com"))
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::ConfigPublicSiteUrlInvalid.as_str()
    );
}

#[actix_web::test]
async fn auth_passkey_register_login_and_replay_protection() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    assert_eq!(passkey["name"], "Laptop");
    assert_eq!(passkey["sign_count"], 0);
    let user_id = admin_user_id(&state).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/passkeys")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["limit"], 20);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"]["items"][0]["name"], "Laptop");

    let (flow_id, challenge) = passkey_login_start(&app).await;
    assert!(challenge.public_key.allow_credentials.is_empty());
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");
    let replay_credential = credential.clone();
    let active_sessions_before_login = listed_sessions(&app, &access).await.len();

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 200);
    let login_access = common::extract_cookie(&resp, "ygg-access").unwrap();
    let login_refresh = common::extract_cookie(&resp, "ygg-refresh").unwrap();
    assert!(!login_access.is_empty());
    assert!(!login_refresh.is_empty());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());

    let sessions = listed_sessions(&app, &login_access).await;
    assert_eq!(sessions.len(), active_sessions_before_login + 1);
    assert!(
        sessions
            .iter()
            .any(|session| session["user_agent"] == "AsterYggdrasil Passkey Test/1.0")
    );

    let resp = passkey_login_finish(&app, &flow_id, replay_credential).await;
    assert_eq!(resp.status(), 401);
}

/// A passkey assertion whose signature counter fell back is refused, and recorded as a
/// `user_passkey_counter_regression` audit entry before the standing refusal: the tamper
/// below pushes the stored counter ahead of the authenticator's, so the next assertion
/// stalls against it — the clone hallmark webauthn-rs rejects on its own.
#[actix_web::test]
async fn auth_passkey_login_audits_a_counter_regression_and_still_refuses() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(&state).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    // First login: the soft authenticator's counter moves 0 -> 1 and the stored credential
    // follows it, so the counter check below starts from a genuinely advanced state.
    let (flow_id, challenge) = passkey_login_start(&app).await;
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");
    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 200);

    let after_first_login =
        passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
            .await
            .expect("stored passkey lookup should succeed")
            .expect("stored passkey should survive the first login");
    let mut credential_json: Value = serde_json::from_str(&after_first_login.credential.0)
        .expect("stored credential should be JSON");
    assert_eq!(
        credential_json["cred"]["counter"], 1,
        "the first login advances the stored counter to the assertion's"
    );
    // Simulate a cloned credential: the server's stored counter jumps ahead of the
    // authenticator's (whose next assertion carries 2), which is the compromise signal.
    credential_json["cred"]["counter"] = serde_json::json!(3);
    let tampered = StoredPasskeyCredential(
        serde_json::to_string(&credential_json).expect("tampered credential should serialize"),
    );
    passkey::ActiveModel {
        id: Set(passkey_id),
        credential: Set(tampered),
        sign_count: Set(3),
        ..Default::default()
    }
    .update(state.writer_db())
    .await
    .expect("tampered passkey should update");

    let (flow_id, challenge) = passkey_login_start(&app).await;
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &after_first_login);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");
    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 401);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCredentialsFailed.as_str());

    let entries = common::audit_entries(
        &state,
        aster_yggdrasil::services::ops::audit::AuditAction::UserPasskeyCounterRegression,
    )
    .await;
    assert_eq!(entries.len(), 1, "the stalled counter is audited once");
    assert_eq!(entries[0].user_id, user_id);
    assert_eq!(entries[0].entity_type.as_str(), "passkey");
    assert_eq!(entries[0].entity_id, Some(passkey_id));
    assert_eq!(entries[0].entity_name.as_deref(), Some("Laptop"));
    let details: Value = serde_json::from_str(
        entries[0]
            .details
            .as_deref()
            .expect("the regression entry carries details"),
    )
    .expect("audit details should be JSON");
    assert_eq!(
        details["sign_count"], 3,
        "the entry reports the stored counter"
    );
    assert!(
        entries[0].ip_address.is_some(),
        "the entry keeps the requesting client's address"
    );
}

#[actix_web::test]
async fn auth_passkey_conditional_login_preserves_mediation() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(&state).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    let (flow_id, challenge) = conditional_passkey_login_start(&app).await;
    assert!(challenge.public_key.allow_credentials.is_empty());
    assert!(matches!(challenge.mediation, Some(Mediation::Conditional)));

    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 200);
    assert!(common::extract_cookie(&resp, "ygg-access").is_some());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
}

/// The passkey is the source of truth: an identifier in the start body names no account,
/// and the assertion signs in the account the passkey belongs to.
#[actix_web::test]
async fn auth_passkey_login_signs_in_the_passkey_account_regardless_of_identifier() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(&state).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    let (flow_id, challenge) = passkey_login_start_with_body(
        &app,
        serde_json::json!({ "identifier": "other@example.com" }),
    )
    .await;
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 200);
    let login_access = common::extract_cookie(&resp, "ygg-access").expect("access cookie missing");
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&login_access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["username"], "admin");
    assert_eq!(body["data"]["email"], "admin@example.com");
}

/// An assertion that does not verify against the flow's challenge is refused with 401.
#[actix_web::test]
async fn auth_passkey_login_rejects_an_invalid_assertion() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(&state).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("stored passkey should exist");

    let (flow_id, _challenge) = passkey_login_start(&app).await;
    let (_other_flow, other_challenge) = passkey_login_start(&app).await;
    let (other_challenge, user_handle) =
        allow_test_passkey_credential(other_challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), other_challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 401);
    assert!(common::extract_cookie(&resp, "ygg-access").is_none());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCredentialsFailed.as_str());
}

#[actix_web::test]
async fn auth_passkey_login_policy_disables_start_and_finish_without_deleting_credentials() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");

    let (mut softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let user_id = admin_user_id(&state).await;
    let passkey_id = passkey["id"].as_i64().expect("passkey id should exist");
    let stored_passkey = passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
        .await
        .expect("stored passkey lookup should succeed")
        .expect("registered passkey should remain stored");

    let (flow_id, challenge) = passkey_login_start(&app).await;
    let (challenge, user_handle) = allow_test_passkey_credential(challenge, &stored_passkey);
    let mut credential = softpasskey
        .do_authentication(Url::parse(TEST_BROWSER_ORIGIN).unwrap(), challenge)
        .expect("soft passkey authentication should succeed");
    credential.response.user_handle = Some(user_handle.as_bytes().to_vec());
    let credential = serde_json::to_value(credential).expect("credential should serialize");

    crate::common::apply_setting(
        &state,
        aster_yggdrasil::config::auth_runtime::AUTH_PASSKEY_LOGIN_ENABLED.key(),
        "false",
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/login/start")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasskeyLoginDisabled.as_str()
    );

    let resp = passkey_login_finish(&app, &flow_id, credential).await;
    assert_eq!(resp.status(), 403);
    assert!(common::extract_cookie(&resp, "ygg-access").is_none());
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::AuthPasskeyLoginDisabled.as_str()
    );

    let stored_after_disable =
        passkey_repo::find_by_id_for_user(state.writer_db(), passkey_id, user_id)
            .await
            .expect("stored passkey lookup should succeed");
    assert!(
        stored_after_disable.is_some(),
        "disabling passkey login must not delete registered credentials"
    );
}

#[actix_web::test]
async fn passkeys_list_clamps_limit_and_uses_cursor() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");
    let user_id = admin_user_id(&state).await;
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    for index in 0..3 {
        passkey::ActiveModel {
            user_id: Set(user_id),
            credential_id: Set(format!("credential-{index}")),
            user_handle: Set(uuid::Uuid::new_v4().to_string()),
            credential: Set(StoredPasskeyCredential("{}".to_string())),
            name: Set(format!("Device {index}")),
            transports: Set(None),
            backup_eligible: Set(false),
            backed_up: Set(false),
            sign_count: Set(0),
            created_at: Set(now + Duration::seconds(index)),
            updated_at: Set(now + Duration::seconds(index)),
            last_used_at: Set(None),
            ..Default::default()
        }
        .insert(state.writer_db())
        .await
        .expect("passkey should insert");
    }

    let req = crate::common::request::get()
        .uri("/api/v1/auth/passkeys?limit=9999")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 3);
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["name"], "Device 2");
    assert_eq!(items[1]["name"], "Device 1");
    assert_eq!(items[2]["name"], "Device 0");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/passkeys?limit=1")
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let first_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(first_page_items.len(), 1);
    assert_eq!(first_page_items[0]["name"], "Device 2");
    let next_cursor = &body["data"]["next_cursor"];
    let after_created_at = next_cursor["value"]
        .as_str()
        .expect("next cursor should include created_at value");
    let after_id = next_cursor["id"]
        .as_i64()
        .expect("next cursor should include passkey id");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/auth/passkeys?limit=1&after_created_at={}&after_id={after_id}",
            urlencoding::encode(after_created_at),
        ))
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let second_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(second_page_items.len(), 1);
    assert_eq!(second_page_items[0]["name"], "Device 1");
}

#[actix_web::test]
async fn auth_passkey_errors_keep_their_specific_codes() {
    let state = common::setup_with_memory_cache().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, _refresh, csrf) = login_session!(app, "admin", "password1234");
    let (_softpasskey, passkey) = register_test_passkey(&app, &access, &csrf, "Laptop").await;
    let admin_passkey_id = passkey["id"].as_i64().expect("passkey id should exist");

    // A missing login challenge answers its own expired code, not auth.token_invalid.
    let missing = passkey_login_finish(&app, "missing-flow", serde_json::json!({})).await;
    assert_eq!(missing.status(), 401);
    let body: Value = test::read_body_json(missing).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::PasskeyChallengeExpired.as_str()
    );

    // A malformed credential answers passkey.credential_invalid.
    let (flow_id, _challenge) = passkey_login_start(&app).await;
    let malformed = passkey_login_finish(&app, &flow_id, serde_json::json!({})).await;
    assert_eq!(malformed.status(), 400);
    let body: Value = test::read_body_json(malformed).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::PasskeyCredentialInvalid.as_str()
    );

    // Deleting a passkey that is not the account's answers passkey.not_found.
    let req = crate::common::request::delete()
        .uri("/api/v1/auth/passkeys/999999")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(common::csrf_header(&csrf))
        .insert_header(("Cookie", access_and_csrf_cookie_header(&access, &csrf)))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::PasskeyNotFound.as_str());

    // A registration challenge belongs to the account that started it.
    let (flow_id, _challenge) = start_passkey_registration(&app, &access, &csrf, "Laptop").await;
    let _ = register_user!(
        app,
        "passkey_other",
        "passkey-other@example.com",
        "password1234"
    );
    let (other_access, _other_refresh, other_csrf) =
        login_session!(app, "passkey_other", "password1234");

    // Another account's passkey answers the same passkey.not_found as a missing id.
    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/auth/passkeys/{admin_passkey_id}"))
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(common::csrf_header(&other_csrf))
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(&other_access, &other_csrf),
        ))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::PasskeyNotFound.as_str());

    let req = crate::common::request::post()
        .uri("/api/v1/auth/passkeys/register/finish")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", TEST_BROWSER_ORIGIN))
        .insert_header(common::csrf_header(&other_csrf))
        .insert_header((
            "Cookie",
            access_and_csrf_cookie_header(&other_access, &other_csrf),
        ))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "flow_id": flow_id,
            "credential": {},
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(
        body["code"],
        AsterErrorCode::PasskeyChallengeInvalid.as_str()
    );
}
