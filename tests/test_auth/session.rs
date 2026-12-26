//! Sign-in, cookie session lifecycle and session management flows.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::*;
#[actix_web::test]
async fn auth_login_sets_http_only_session_cookies_without_token_body() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let access = common::extract_cookie(&resp, "ygg-access").expect("access cookie missing");
    let refresh = common::extract_cookie(&resp, "ygg-refresh").expect("refresh cookie missing");
    let csrf = common::extract_cookie(&resp, "ygg-csrf").expect("csrf cookie missing");
    assert!(!access.is_empty());
    assert!(!refresh.is_empty());
    assert!(!csrf.is_empty());
    let (_, restriction) = live_session(&state, &access)
        .await
        .expect("the access cookie names a live session");
    assert_eq!(restriction, Restriction::None);
    assert!(
        live_session(&state, &refresh).await.is_none(),
        "the refresh cookie is not an access token"
    );

    let access_cookie = resp
        .response()
        .cookies_0_18()
        .find(|cookie| cookie.name() == "ygg-access")
        .expect("access cookie missing");
    assert_eq!(access_cookie.path(), Some("/"));
    assert_eq!(access_cookie.same_site(), Some(SameSite::Lax));
    assert_eq!(access_cookie.http_only(), Some(true));

    let refresh_cookie = resp
        .response()
        .cookies_0_18()
        .find(|cookie| cookie.name() == "ygg-refresh")
        .expect("refresh cookie missing");
    assert_eq!(refresh_cookie.path(), Some("/"));
    assert_eq!(refresh_cookie.same_site(), Some(SameSite::Lax));
    assert_eq!(refresh_cookie.http_only(), Some(true));

    let csrf_cookie = resp
        .response()
        .cookies_0_18()
        .find(|cookie| cookie.name() == "ygg-csrf")
        .expect("csrf cookie missing");
    assert_eq!(csrf_cookie.path(), Some("/"));
    assert_eq!(csrf_cookie.same_site(), Some(SameSite::Lax));
    assert_ne!(csrf_cookie.http_only(), Some(true));

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
    assert!(body["data"]["expires_in"].is_number());
    assert!(body["data"]["access_token"].is_null());
    assert!(body["data"]["refresh_token"].is_null());
    assert!(body["data"]["user"].is_null());
}

#[actix_web::test]
async fn auth_cookie_session_can_read_me_refresh_and_logout() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "password1234"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let access = common::extract_cookie(&resp, "ygg-access").expect("access cookie missing");
    let refresh = common::extract_cookie(&resp, "ygg-refresh").expect("refresh cookie missing");
    let csrf = common::extract_cookie(&resp, "ygg-csrf").expect("csrf cookie missing");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(("Cookie", common::access_cookie_header(&access)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["username"], "admin");
    assert_eq!(body["data"]["role"], "admin");
    assert_eq!(body["data"]["session_status"], "authenticated");

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rotated_access =
        common::extract_cookie(&resp, "ygg-access").expect("rotated access cookie missing");
    let rotated_refresh =
        common::extract_cookie(&resp, "ygg-refresh").expect("rotated refresh cookie missing");
    let rotated_csrf =
        common::extract_cookie(&resp, "ygg-csrf").expect("rotated csrf cookie missing");
    assert!(!rotated_access.is_empty());
    assert_ne!(rotated_refresh, refresh);
    assert_ne!(rotated_csrf, csrf);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
    assert!(body["data"]["expires_in"].is_number());
    assert!(body["data"]["access_token"].is_null());
    assert!(body["data"]["refresh_token"].is_null());

    let (session, _) = live_session(&state, &access)
        .await
        .expect("the signed-in session is live");
    assert_eq!(
        live_session(&state, &rotated_access)
            .await
            .map(|(rotated, _)| rotated),
        Some(session.clone()),
        "a refresh rotates the same session"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/logout")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&rotated_csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &rotated_access,
                &rotated_refresh,
                &rotated_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        common::extract_cookie(&resp, "ygg-access").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "ygg-refresh").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "ygg-csrf").as_deref(),
        Some("")
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["revoked"], true);

    assert!(
        live_session(&state, &rotated_access).await.is_none(),
        "signing out ends the session"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&rotated_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&rotated_refresh, &rotated_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
}

#[actix_web::test]
async fn auth_sessions_mark_current_and_revoke_selected_session() {
    let state = common::setup().await;
    configure_passkey_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (other_access, other_refresh, other_csrf) = login_session!(app, "admin", "password1234");
    let (current_access, current_refresh, current_csrf) =
        login_session!(app, "admin", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/sessions")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());
    let sessions = body["data"]["items"]
        .as_array()
        .expect("sessions response should be an array");
    assert_eq!(
        sessions
            .iter()
            .filter(|session| session["is_current"].as_bool() == Some(true))
            .count(),
        1
    );

    let (other_session, _) = live_session(&state, &other_access)
        .await
        .expect("other session should be live");
    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/auth/sessions/{}", other_session.as_str()))
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&current_csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&other_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&other_refresh, &other_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
}

#[actix_web::test]
async fn auth_sessions_list_clamps_limit_and_uses_cursor() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (_first_access, _first_refresh, _first_csrf) = login_session!(app, "admin", "password1234");
    let (current_access, current_refresh, current_csrf) =
        login_session!(app, "admin", "password1234");
    let _ = login_session!(app, "admin", "password1234");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/sessions?limit=9999")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert!(body["data"]["total"].as_u64().unwrap() >= 3);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/sessions?limit=1")
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let first_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(first_page_items.len(), 1);
    let next_cursor = &body["data"]["next_cursor"];
    let after_last_seen_at = next_cursor["value"]
        .as_str()
        .expect("next cursor should include last_seen_at value");
    let after_id = next_cursor["id"]
        .as_str()
        .expect("next cursor should include session id");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/auth/sessions?limit=1&after_last_seen_at={}&after_id={}",
            urlencoding::encode(after_last_seen_at),
            urlencoding::encode(after_id),
        ))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let second_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(second_page_items.len(), 1);
    assert_ne!(second_page_items[0]["id"], first_page_items[0]["id"]);
}

#[actix_web::test]
async fn auth_sessions_revoke_others_keeps_current_session() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);
    let (_other_access, other_refresh, other_csrf) = login_session!(app, "admin", "password1234");
    let (current_access, current_refresh, current_csrf) =
        login_session!(app, "admin", "password1234");

    let req = crate::common::request::delete()
        .uri("/api/v1/auth/sessions/others")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&current_csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(
                &current_access,
                &current_refresh,
                &current_csrf,
            ),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["removed"], 2);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&other_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&other_refresh, &other_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&current_csrf))
        .insert_header((
            "Cookie",
            common::refresh_cookie_header(&current_refresh, &current_csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
}

#[actix_web::test]
async fn auth_sessions_revoke_current_clears_cookies_and_blocks_refresh() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let _ = setup_admin!(app);
    let (access, refresh, csrf) = login_session!(app, "admin", "password1234");
    let (session, _) = live_session(&state, &access)
        .await
        .expect("current session should be live");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/auth/sessions/{}", session.as_str()))
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header((
            "Cookie",
            common::access_and_refresh_cookie_header(&access, &refresh, &csrf),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        common::extract_cookie(&resp, "ygg-access").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "ygg-refresh").as_deref(),
        Some("")
    );
    assert_eq!(
        common::extract_cookie(&resp, "ygg-csrf").as_deref(),
        Some("")
    );

    let req = crate::common::request::post()
        .uri("/api/v1/auth/refresh")
        .insert_header(("Host", "localhost:8080"))
        .insert_header(("Origin", "http://localhost:8080"))
        .insert_header(common::csrf_header(&csrf))
        .insert_header(("Cookie", common::refresh_cookie_header(&refresh, &csrf)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);
    // The refused refresh keeps the error's own answer: its JSON body and Content-Type, with the
    // clearing cookies added.
    assert_eq!(
        resp.headers()
            .get(actix_web::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
    assert!(
        resp.headers()
            .get_all(actix_web::http::header::SET_COOKIE)
            .next()
            .is_some(),
        "a refused refresh clears the session cookies"
    );
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthTokenInvalid.as_str());
}

#[actix_web::test]
async fn auth_errors_use_stable_public_codes_without_internal_code() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let _ = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/auth/login")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "identifier": "admin",
            "password": "wrong-password"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], AsterErrorCode::AuthCredentialsFailed.as_str());
    // The redundant per-error code was dropped with the Forge envelope move;
    // the top-level code is the stable public contract.
    assert!(body["error"].is_null());
    assert!(body["internal_code"].is_null());
}
