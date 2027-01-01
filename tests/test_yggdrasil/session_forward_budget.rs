//! Session-forward upstream bodies are read under a byte budget: an upstream
//! above the budget must be refused with a clear failure, never buffered into
//! memory or served truncated. Covers the declared Content-Length precheck,
//! the streamed re-check for chunked bodies, and the upstream profile JSON
//! read.

#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Test-only code: fixture sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

use crate::{decode_textures_property, png_texture, setup_yggdrasil_with_memory_cache};
use actix_web::{App, HttpResponse, HttpServer, Responder, test, web};
use aster_yggdrasil::entities::yggdrasil_session_forward_server;
use aster_yggdrasil::services::yggdrasil::session_flow::MAX_FORWARDED_BODY_BYTES;
use aster_yggdrasil::types::yggdrasil::YggdrasilSessionForwardProviderKind;
use base64::Engine;
use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use serde_json::Value;
use std::{sync::Arc, sync::Mutex};

#[derive(Clone)]
enum MockUpstreamTexture {
    /// A small valid PNG, the normal upstream answer.
    Png(Vec<u8>),
    /// A body above the byte budget with a matching Content-Length, so only
    /// the declared-length precheck can refuse it before any byte is buffered.
    OversizedDeclared(Vec<u8>),
    /// A body above the budget sent as chunked stream data without a
    /// Content-Length, so only the streamed budget re-check can refuse it.
    OversizedChunked(Vec<u8>),
}

#[derive(Clone)]
struct MockBudgetServer {
    root_url: String,
    base_url: String,
    request_paths: Arc<Mutex<Vec<&'static str>>>,
    profile: Arc<Mutex<Option<Value>>>,
    texture: MockUpstreamTexture,
}

impl MockBudgetServer {
    fn request_paths(&self) -> Vec<&'static str> {
        self.request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .clone()
    }

    fn set_profile(&self, profile: Value) {
        *self
            .profile
            .lock()
            .expect("profile lock should not be poisoned") = Some(profile);
    }
}

async fn start_mock_budget_server(
    upstream_texture: MockUpstreamTexture,
) -> (MockBudgetServer, actix_web::dev::ServerHandle) {
    async fn has_joined(provider: web::Data<MockBudgetServer>) -> impl Responder {
        provider
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .push("has_joined");
        let profile = provider
            .profile
            .lock()
            .expect("profile lock should not be poisoned")
            .clone()
            .expect("mock profile should exist for a 200 response");
        HttpResponse::Ok().json(profile)
    }

    async fn texture(provider: web::Data<MockBudgetServer>) -> impl Responder {
        provider
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .push("texture");
        match &provider.texture {
            MockUpstreamTexture::OversizedChunked(bytes) => {
                let chunk = bytes.clone();
                HttpResponse::Ok()
                    .content_type("image/png")
                    .streaming(futures::stream::once(async move {
                        Ok::<web::Bytes, std::io::Error>(web::Bytes::from(chunk))
                    }))
            }
            MockUpstreamTexture::Png(bytes) | MockUpstreamTexture::OversizedDeclared(bytes) => {
                HttpResponse::Ok()
                    .content_type("image/png")
                    .body(bytes.clone())
            }
        }
    }

    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("listener should bind");
    let addr = listener.local_addr().expect("listener addr should exist");
    let root_url = format!("http://127.0.0.1:{}", addr.port());
    let base_url = format!("{root_url}/api/yggdrasil");
    let provider = MockBudgetServer {
        base_url: base_url.clone(),
        root_url,
        request_paths: Arc::new(Mutex::new(Vec::new())),
        profile: Arc::new(Mutex::new(None)),
        texture: upstream_texture,
    };
    let app_provider = provider.clone();
    let server = HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(app_provider.clone()))
            .route(
                "/api/yggdrasil/sessionserver/session/minecraft/hasJoined",
                web::get().to(has_joined),
            )
            .route("/textures/remote-skin", web::get().to(texture))
    })
    .workers(1)
    .listen(listener)
    .expect("mock budget server should listen")
    .run();
    let handle = server.handle();
    tokio::spawn(server);
    (provider, handle)
}

async fn insert_remote_upstream(
    state: &aster_yggdrasil::runtime::AppState,
    display_name: &str,
    base_url: String,
) -> yggdrasil_session_forward_server::Model {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    yggdrasil_session_forward_server::ActiveModel {
        display_name: Set(display_name.to_string()),
        provider_kind: Set(YggdrasilSessionForwardProviderKind::Remote),
        base_url: Set(Some(base_url)),
        enabled: Set(true),
        priority: Set(10),
        weight: Set(1),
        timeout_ms: Set(1500),
        texture_forward_enabled: Set(true),
        last_checked_at: Set(None),
        last_success_at: Set(None),
        last_failure_at: Set(None),
        last_failure_message: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(state.writer_db())
    .await
    .expect("remote upstream should insert")
}

/// Signs a remote profile with a texture URL on the mock and returns the
/// signed profile JSON the mock's hasJoined endpoint answers with.
fn remote_profile_with_mock_texture(mock: &MockBudgetServer, profile_id: &str) -> Value {
    let remote_textures_value = base64::engine::general_purpose::STANDARD.encode(
        serde_json::to_vec(&serde_json::json!({
            "timestamp": 1,
            "profileId": profile_id,
            "profileName": "BudgetUser",
            "textures": {
                "SKIN": {
                    "url": format!("{}/textures/remote-skin", mock.root_url)
                }
            }
        }))
        .expect("remote textures json should serialize"),
    );
    serde_json::json!({
        "id": profile_id,
        "name": "BudgetUser",
        "properties": [
            {
                "name": "textures",
                "value": remote_textures_value,
                "signature": "remote-signature"
            }
        ]
    })
}

/// Inserts the mock as the only remote upstream with texture forwarding and
/// returns the forwarded-texture path on this instance that proxies the
/// mock's texture body.
async fn forwarded_texture_path(
    state: &aster_yggdrasil::runtime::AppState,
    mock: &MockBudgetServer,
    profile_id: &str,
) -> String {
    insert_remote_upstream(state, "budget upstream", mock.base_url.clone()).await;
    let app = create_test_app!(state.clone());
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=BudgetUser&serverId=budget-server-{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "the mock profile should match");
    let body: Value = test::read_body_json(resp).await;
    let rewritten_textures = decode_textures_property(&body);
    let forwarded_url = rewritten_textures["textures"]["SKIN"]["url"]
        .as_str()
        .expect("rewritten texture url should exist");
    forwarded_url
        .strip_prefix("http://localhost")
        .expect("forwarded URL should use configured test origin")
        .to_owned()
}

#[actix_web::test]
async fn yggdrasil_forwarded_texture_refuses_upstream_declared_length_over_budget() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let profile_id = "51515151515151515151515151515151";
    let oversized =
        vec![0u8; usize::try_from(MAX_FORWARDED_BODY_BYTES).expect("budget fits usize") + 1];
    let (mock, handle) =
        start_mock_budget_server(MockUpstreamTexture::OversizedDeclared(oversized)).await;
    mock.set_profile(remote_profile_with_mock_texture(&mock, profile_id));
    let forwarded_path = forwarded_texture_path(&state, &mock, profile_id).await;

    let app = create_test_app!(state.clone());
    let req = crate::common::request::get()
        .uri(&forwarded_path)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        actix_web::http::StatusCode::BAD_GATEWAY,
        "an upstream body with a Content-Length above the budget must be refused"
    );
    assert_eq!(
        mock.request_paths(),
        vec!["has_joined", "texture"],
        "the upstream texture endpoint must have been hit before the refusal"
    );

    handle.stop(true).await;
}

#[actix_web::test]
async fn yggdrasil_forwarded_texture_refuses_streamed_body_over_budget() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let profile_id = "52525252525252525252525252525252";
    let oversized =
        vec![0u8; usize::try_from(MAX_FORWARDED_BODY_BYTES).expect("budget fits usize") + 1];
    let (mock, handle) =
        start_mock_budget_server(MockUpstreamTexture::OversizedChunked(oversized)).await;
    mock.set_profile(remote_profile_with_mock_texture(&mock, profile_id));
    let forwarded_path = forwarded_texture_path(&state, &mock, profile_id).await;

    let app = create_test_app!(state.clone());
    let req = crate::common::request::get()
        .uri(&forwarded_path)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        actix_web::http::StatusCode::BAD_GATEWAY,
        "a chunked upstream body that grows past the budget must be refused mid-stream"
    );
    assert_eq!(
        mock.request_paths(),
        vec!["has_joined", "texture"],
        "the upstream texture endpoint must have been hit before the refusal"
    );

    handle.stop(true).await;
}

#[actix_web::test]
async fn forwarded_profile_names_must_be_safe_even_under_a_permissive_regex() {
    let state = setup_yggdrasil_with_memory_cache().await;
    crate::common::store_setting(
        &state,
        aster_yggdrasil::config::yggdrasil::YGGDRASIL_PROFILE_NAME_POLICY.key(),
        "(?s).+",
    )
    .await;
    let (mock, handle) =
        start_mock_budget_server(MockUpstreamTexture::Png(png_texture(64, 64))).await;
    insert_remote_upstream(&state, "profile spelling", mock.base_url.clone()).await;
    let app = create_test_app!(state);
    for (name, status) in [
        ("Budget\u{202e}User", 204),
        ("Budget\nUser", 204),
        ("BudgetUser", 200),
    ] {
        mock.set_profile(serde_json::json!({
            "id": "53535353535353535353535353535353",
            "name": name,
        }));
        let request = crate::common::request::get()
            .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=BudgetUser&serverId=remote-name")
            .to_request();
        assert_eq!(test::call_service(&app, request).await.status(), status);
    }
    mock.set_profile(serde_json::json!({
        "id": "53535353535353535353535353535353",
        "name": "e\u{301}".repeat(16),
    }));
    let composed = "é".repeat(16);
    let request = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username={}&serverId=remote-nfc",
            urlencoding::encode(&composed)
        ))
        .to_request();
    let resp = test::call_service(&app, request).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["name"], composed);
    handle.stop(true).await;
}

#[actix_web::test]
async fn yggdrasil_has_joined_refuses_oversized_upstream_profile_body() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let profile_id = "53535353535353535353535353535353";
    let (mock, handle) =
        start_mock_budget_server(MockUpstreamTexture::Png(png_texture(64, 64))).await;
    let budget_len = usize::try_from(MAX_FORWARDED_BODY_BYTES).expect("budget fits usize");
    mock.set_profile(serde_json::json!({
        "id": profile_id,
        "name": "BudgetUser",
        "properties": [],
        "padding": "x".repeat(budget_len + 64),
    }));
    let upstream =
        insert_remote_upstream(&state, "oversized profile upstream", mock.base_url.clone()).await;

    let app = create_test_app!(state.clone());
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=BudgetUser&serverId=oversized-profile-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        204,
        "an upstream profile above the budget must be refused, leaving no match"
    );
    assert_eq!(
        mock.request_paths(),
        vec!["has_joined"],
        "the upstream profile endpoint must have been hit before the refusal"
    );

    let row = yggdrasil_session_forward_server::Entity::find_by_id(upstream.id)
        .one(state.writer_db())
        .await
        .expect("upstream row query should succeed")
        .expect("upstream row should exist");
    assert!(
        row.last_failure_at.is_some(),
        "the oversized profile body must be recorded as an upstream failure"
    );
    let message = row.last_failure_message.as_deref().unwrap_or_default();
    // The mock answers with a real Content-Length, so this names the
    // declared-length precheck specifically, not the streamed re-check.
    assert!(
        message.contains("declared Content-Length"),
        "failure message should name the declared-length precheck: {message}"
    );

    handle.stop(true).await;
}
