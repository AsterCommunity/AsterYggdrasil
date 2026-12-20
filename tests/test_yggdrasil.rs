//! Integration tests for Yggdrasil launcher authentication.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

#[macro_use]
mod common;

use actix_web::{App, HttpResponse, HttpServer, Responder, http::header, test, web};
use aster_forge_crypto::sha256_hex;
use aster_yggdrasil::config::RateLimitConfig;
use aster_yggdrasil::config::auth_runtime::AUTH_ALLOW_USER_REGISTRATION;
use aster_yggdrasil::config::site_url::PUBLIC_SITE_URL;
use aster_yggdrasil::config::texture_library::{
    TEXTURE_LIBRARY_ENABLED, TEXTURE_LIBRARY_REVIEW_REQUIRED,
};
use aster_yggdrasil::config::yggdrasil::{
    YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN, YGGDRASIL_ENABLE_MOJANG_ANTI_FEATURES,
    YGGDRASIL_ENABLE_PROFILE_KEY, YGGDRASIL_MAX_TEXTURE_PIXELS, YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES,
    YGGDRASIL_PUBLIC_BASE_URL, YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_TEXTURE_PUBLIC_BASE_URL,
};
use aster_yggdrasil::db::repository::minecraft_profile_repo;
use aster_yggdrasil::db::repository::texture_blob_repo;
use aster_yggdrasil::entities::{
    minecraft_profile_texture, minecraft_texture, texture_blob, wardrobe_item,
    yggdrasil_session_forward_server,
};
use aster_yggdrasil::services::{ops::audit, user};
use aster_yggdrasil::texture_storage::TextureStore;
use aster_yggdrasil::types::{
    user::AvatarSource, yggdrasil::MinecraftTextureModel,
    yggdrasil::YggdrasilSessionForwardProviderKind,
};
use aster_yggdrasil_texture_storage::{ObjectBlobMetadata, TextureStoreError, TextureStoreResult};
use base64::Engine;
use common::accounts::{launcher_session_extras, launcher_token_live, live_launcher_sessions};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, Set};
use serde_json::Value;
use std::{
    fs,
    io::Cursor,
    num::{NonZeroU32, NonZeroU64},
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::io::AsyncRead;

const DEFAULT_STEVE_SKIN_HASH: &str =
    "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";
const DEFAULT_ALEX_SKIN_HASH: &str =
    "394b483392052fb28d6271c736ba0df0394223c93b6348f1f1d135fdb7412daa";

struct FailingObjectStorage;

#[derive(Clone)]
struct MockSessionForwardServer {
    base_url: String,
    root_url: String,
    request_paths: Arc<Mutex<Vec<String>>>,
    profile: Arc<Mutex<Option<Value>>>,
    status: u16,
    user_agents: Arc<Mutex<Vec<String>>>,
    texture_bytes: Vec<u8>,
}

impl MockSessionForwardServer {
    fn new(root_url: String, base_url: String, status: u16, profile: Option<Value>) -> Self {
        Self {
            base_url,
            root_url,
            request_paths: Arc::new(Mutex::new(Vec::new())),
            profile: Arc::new(Mutex::new(profile)),
            status,
            user_agents: Arc::new(Mutex::new(Vec::new())),
            texture_bytes: png_texture(64, 64),
        }
    }
}

#[async_trait::async_trait]
impl TextureStore for FailingObjectStorage {
    fn backend_name(&self) -> &'static str {
        "failing"
    }

    async fn put_file(&self, _storage_key: &str, _local_path: &Path) -> TextureStoreResult<String> {
        Err(TextureStoreError::backend(
            "S3 object upload failed: endpoint=https://s3.internal, bucket=private, source=connection refused",
        ))
    }

    async fn get_stream(
        &self,
        _storage_key: &str,
    ) -> TextureStoreResult<Box<dyn AsyncRead + Unpin + Send>> {
        Err(TextureStoreError::backend("failing test storage"))
    }

    async fn delete(&self, _storage_key: &str) -> TextureStoreResult<()> {
        Ok(())
    }

    async fn exists(&self, _storage_key: &str) -> TextureStoreResult<bool> {
        Ok(false)
    }

    async fn metadata(&self, _storage_key: &str) -> TextureStoreResult<ObjectBlobMetadata> {
        Err(TextureStoreError::backend("failing test storage"))
    }

    async fn list_keys(&self, _prefix: &str) -> TextureStoreResult<Vec<String>> {
        Ok(Vec::new())
    }
}

async fn setup_yggdrasil() -> aster_yggdrasil::runtime::AppState {
    let state = common::setup().await;
    // `cargo test` shares one process per binary; drop in-process texture
    // byte caches so cases exercising miss/failure paths stay isolated.
    aster_yggdrasil::services::texture::clear_texture_byte_caches_for_tests();
    configure_yggdrasil_public_site_url(&state).await;
    state
}

async fn setup_yggdrasil_with_isolated_storage() -> (
    aster_yggdrasil::runtime::AppState,
    aster_forge_utils::raii::TempDirGuard,
) {
    let (state, guard) = common::setup_with_isolated_storage().await;
    aster_yggdrasil::services::texture::clear_texture_byte_caches_for_tests();
    configure_yggdrasil_public_site_url(&state).await;
    (state, guard)
}

async fn setup_yggdrasil_with_memory_cache() -> aster_yggdrasil::runtime::AppState {
    let state = common::setup_with_memory_cache().await;
    aster_yggdrasil::services::texture::clear_texture_byte_caches_for_tests();
    configure_yggdrasil_public_site_url(&state).await;
    state
}

/// Yggdrasil with an `auth` tier of one attempt a minute: Forge's credential verifier takes every
/// password attempt (`authenticate`, `signout`) from that identifier's bucket (AsterForge #743).
/// The attempts below come from distinct peers, so the per-IP tier on the same setting never
/// answers for them.
async fn setup_yggdrasil_with_strict_auth_rate_limit() -> aster_yggdrasil::runtime::AppState {
    let state = common::setup_with_config(|config| {
        config.rate_limit = RateLimitConfig {
            enabled: true,
            auth: aster_forge_cache::GcraLimitConfig::new(
                NonZeroU64::new(60).unwrap(),
                NonZeroU32::new(1).unwrap(),
            )
            .unwrap(),
            ..Default::default()
        };
    })
    .await;
    aster_yggdrasil::services::texture::clear_texture_byte_caches_for_tests();
    configure_yggdrasil_public_site_url(&state).await;
    state
}

/// A peer no other attempt in this binary used: the per-IP tier never counts two attempts
/// together.
fn fresh_peer() -> std::net::SocketAddr {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let [high, low] = n.to_be_bytes();
    std::net::SocketAddr::from(([10, 77, high, low], 40_000))
}

async fn start_mock_session_forward_server(
    status: u16,
    profile: Option<Value>,
) -> (MockSessionForwardServer, actix_web::dev::ServerHandle) {
    async fn has_joined(
        provider: web::Data<MockSessionForwardServer>,
        req: actix_web::HttpRequest,
    ) -> impl Responder {
        provider
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .push(req.path().to_string());
        if let Some(user_agent) = req
            .headers()
            .get(header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
        {
            provider
                .user_agents
                .lock()
                .expect("user agents lock should not be poisoned")
                .push(user_agent.to_string());
        }
        let status = actix_web::http::StatusCode::from_u16(provider.status)
            .expect("mock status should be valid");
        if status == actix_web::http::StatusCode::OK {
            return HttpResponse::Ok().json(
                provider
                    .profile
                    .lock()
                    .expect("profile lock should not be poisoned")
                    .clone()
                    .expect("mock profile should exist for 200 response"),
            );
        }
        HttpResponse::build(status).finish()
    }

    async fn texture(provider: web::Data<MockSessionForwardServer>) -> impl Responder {
        HttpResponse::Ok()
            .content_type("image/png")
            .body(provider.texture_bytes.clone())
    }

    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("listener should bind");
    let addr = listener.local_addr().expect("listener addr should exist");
    let root_url = format!("http://127.0.0.1:{}", addr.port());
    let base_url = format!("{root_url}/api/yggdrasil");
    let provider = MockSessionForwardServer::new(root_url, base_url, status, profile);
    let app_provider = provider.clone();
    let server = HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(app_provider.clone()))
            .route(
                "/api/yggdrasil/sessionserver/session/minecraft/hasJoined",
                web::get().to(has_joined),
            )
            .route("/session/minecraft/hasJoined", web::get().to(has_joined))
            .route("/textures/remote-skin", web::get().to(texture))
    })
    .workers(1)
    .listen(listener)
    .expect("mock session forward server should listen")
    .run();
    let handle = server.handle();
    tokio::spawn(server);
    (provider, handle)
}

async fn configure_yggdrasil_public_site_url(state: &aster_yggdrasil::runtime::AppState) {
    common::store_setting(state, PUBLIC_SITE_URL.key(), r#"["http://localhost"]"#).await;
}

async fn create_operator_user<S, B>(
    app: &S,
    admin_access: &str,
    username: &str,
    email: &str,
    scopes: &[&str],
) -> String
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let req = crate::common::request::post()
        .uri("/api/v1/admin/users")
        .insert_header(common::bearer_header(admin_access))
        .set_json(serde_json::json!({
            "username": username,
            "email": email,
            "password": "password1234",
            "role": "operator",
            "operator_scopes": scopes
        }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 201);
    login_user!(app, username, "password1234")
}

async fn publish_test_library_texture<S, B>(
    app: &S,
    admin_access: &str,
    owner_access: &str,
    name: &str,
    color: image::Rgba<u8>,
) -> (i64, i64)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let skin = png_texture_with_color(64, 64, color);
    let (content_type, body) = texture_multipart_body_with_name(Some("default"), Some(name), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(owner_access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(owner_access))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let submission_body: Value = test::read_body_json(resp).await;
    let round_id = submission_body["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{round_id}/approve"
        ))
        .insert_header(common::bearer_header(admin_access))
        .set_json(serde_json::json!({ "review_note": "publish for report test" }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let approved_body: Value = test::read_body_json(resp).await;
    assert_eq!(approved_body["data"]["library_status"], "published");
    (texture_id, round_id)
}

macro_rules! create_profile {
    ($app:expr, $access:expr, $name:expr) => {{
        let req = crate::common::request::post()
            .uri("/api/v1/profiles/minecraft")
            .insert_header(common::bearer_header($access))
            .set_json(serde_json::json!({ "name": $name }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        body["data"]["id"].as_str().unwrap().to_string()
    }};
}

macro_rules! ygg_login {
    ($app:expr, $username:expr, $client_token:expr) => {{
        let req = crate::common::request::post()
            .uri("/api/yggdrasil/authserver/authenticate")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "username": $username,
                "password": "password1234",
                "clientToken": $client_token,
                "agent": { "name": "Minecraft", "version": 1 }
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        YggLogin {
            access_token: body["accessToken"].as_str().unwrap().to_string(),
        }
    }};
}

macro_rules! assert_minecraft_services_not_found {
    ($app:expr, $method:ident, $uri:expr, $path:expr) => {{
        let req = crate::common::request::$method().uri($uri).to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 404);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["path"], $path);
    }};
}

macro_rules! ygg_login_selected {
    ($app:expr, $client_token:expr, $profile_id:expr, $profile_name:expr) => {{
        let req = crate::common::request::post()
            .uri("/api/yggdrasil/authserver/authenticate")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .set_json(serde_json::json!({
                "username": "admin@example.com",
                "password": "password1234",
                "clientToken": $client_token,
                "agent": { "name": "Minecraft", "version": 1 }
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let access_token = body["accessToken"].as_str().unwrap().to_string();

        let req = crate::common::request::post()
            .uri("/api/yggdrasil/authserver/refresh")
            .set_json(serde_json::json!({
                "accessToken": access_token,
                "clientToken": $client_token,
                "selectedProfile": {
                    "id": $profile_id,
                    "name": $profile_name
                }
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["selectedProfile"]["id"], $profile_id);
        YggLogin {
            access_token: body["accessToken"].as_str().unwrap().to_string(),
        }
    }};
}

macro_rules! validate_ygg_token_status {
    ($app:expr, $access_token:expr, $client_token:expr, $status:expr) => {{
        let req = crate::common::request::post()
            .uri("/api/yggdrasil/authserver/validate")
            .set_json(serde_json::json!({
                "accessToken": $access_token,
                "clientToken": $client_token
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), $status);
    }};
}

macro_rules! upload_texture_req {
    ($app:expr, $access_token:expr, $profile_id:expr, $texture_type:expr, $model:expr, $png:expr) => {{
        let (content_type, body) = texture_multipart_body($model, $png);
        let req = crate::common::request::put()
            .uri(&format!(
                "/api/yggdrasil/api/user/profile/{}/{}",
                $profile_id, $texture_type
            ))
            .insert_header(("Authorization", format!("Bearer {}", $access_token)))
            .insert_header(("Content-Type", content_type))
            .set_payload(body)
            .to_request();
        test::call_service(&$app, req).await
    }};
}

macro_rules! upload_wardrobe_texture_req {
    ($app:expr, $access_token:expr, $texture_type:expr, $model:expr, $png:expr) => {{
        let (content_type, body) = texture_multipart_body($model, $png);
        let req = crate::common::request::post()
            .uri(&format!("/api/v1/wardrobe/textures/{}", $texture_type))
            .insert_header(common::bearer_header($access_token))
            .insert_header(("Content-Type", content_type))
            .set_payload(body)
            .to_request();
        test::call_service(&$app, req).await
    }};
}

macro_rules! list_wardrobe_textures_req {
    ($app:expr, $access_token:expr, $uri:expr) => {{
        let req = crate::common::request::get()
            .uri($uri)
            .insert_header(common::bearer_header($access_token))
            .to_request();
        test::call_service(&$app, req).await
    }};
}

macro_rules! post_texture_report_req {
    ($app:expr, $access_token:expr, $texture_id:expr, $reason:expr, $message:expr) => {{
        let req = crate::common::request::post()
            .uri(&format!(
                "/api/v1/texture-library/textures/{}/reports",
                $texture_id
            ))
            .insert_header(common::bearer_header($access_token))
            .set_json(serde_json::json!({
                "reason": $reason,
                "message": $message
            }))
            .to_request();
        test::call_service(&$app, req).await
    }};
}

macro_rules! admin_list_texture_reports_req {
    ($app:expr, $access_token:expr, $uri:expr) => {{
        let req = crate::common::request::get()
            .uri($uri)
            .insert_header(common::bearer_header($access_token))
            .to_request();
        test::call_service(&$app, req).await
    }};
}

macro_rules! profile_textures {
    ($app:expr, $profile_id:expr) => {{
        let req = crate::common::request::get()
            .uri(&format!(
                "/api/yggdrasil/sessionserver/session/minecraft/profile/{}",
                $profile_id
            ))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200);
        let profile_body: Value = test::read_body_json(resp).await;
        decode_textures_property(&profile_body)
    }};
}

#[actix_web::test]
async fn yggdrasil_authenticate_validate_refresh_and_invalidate_flow() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/profiles/minecraft")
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
        .uri("/api/v1/profiles/minecraft")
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
async fn yggdrasil_metadata_capability_flags_follow_runtime_config() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.enable_profile_key"], true);
    assert_eq!(
        metadata["meta"]["feature.enable_mojang_anti_features"],
        true
    );
    assert_eq!(metadata["meta"]["feature.username_check"], true);
    assert!(
        metadata["meta"].get("feature").is_none(),
        "authlib-injector expects dotted feature keys in meta, not nested feature objects"
    );

    for key in [
        YGGDRASIL_ENABLE_PROFILE_KEY.key(),
        YGGDRASIL_ENABLE_MOJANG_ANTI_FEATURES.key(),
    ] {
        common::store_setting(&state, key, "false").await;
    }

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["feature.enable_profile_key"], false);
    assert_eq!(
        metadata["meta"]["feature.enable_mojang_anti_features"],
        false
    );
    assert_eq!(metadata["meta"]["feature.username_check"], true);

    assert_minecraft_services_not_found!(
        app,
        post,
        "/api/yggdrasil/minecraftservices/player/certificates",
        "/player/certificates"
    );
    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/privileges",
        "/privileges"
    );
    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/player/attributes",
        "/player/attributes"
    );
    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/privacy/blocklist",
        "/privacy/blocklist"
    );
}

#[actix_web::test]
async fn yggdrasil_metadata_links_respect_registration_policy() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["links"]["homepage"], "http://localhost/");
    assert_eq!(
        metadata["meta"]["links"]["register"],
        "http://localhost/app/register"
    );

    common::store_setting(&state, AUTH_ALLOW_USER_REGISTRATION.key(), "false").await;

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    assert_eq!(metadata["meta"]["links"]["homepage"], "http://localhost/");
    assert!(
        metadata["meta"]["links"].get("register").is_none(),
        "metadata must not advertise a closed registration entrypoint"
    );
}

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
async fn yggdrasil_unmatched_routes_use_minecraft_services_not_found_shape() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    assert_minecraft_services_not_found!(
        app,
        get,
        "/api/yggdrasil/minecraftservices/asds",
        "/asds"
    );
    assert_minecraft_services_not_found!(app, get, "/api/yggdrasil/asds", "/asds");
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

#[actix_web::test]
async fn yggdrasil_dto_validation_uses_protocol_error_shape() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": "   "
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], "IllegalArgumentException");
    assert!(
        body["errorMessage"]
            .as_str()
            .unwrap()
            .contains("value cannot be empty")
    );
    assert!(body["code"].is_null());
}

#[actix_web::test]
async fn yggdrasil_api_root_lives_under_subpath_and_frontend_keeps_root() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    for uri in ["/api/yggdrasil", "/api/yggdrasil/"] {
        let req = crate::common::request::get().uri(uri).to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-cache, no-store, must-revalidate")
        );
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["meta"]["implementationName"], "AsterYggdrasil");
        assert!(body["skinDomains"].as_array().is_some());
    }

    let req = crate::common::request::get().uri("/").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("x-authlib-injector-api-location")
            .and_then(|value| value.to_str().ok()),
        Some("/api/yggdrasil/")
    );
    assert!(
        resp.headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/html"))
    );
}

#[actix_web::test]
async fn minecraft_profile_management_validates_names_and_lists_profiles() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    for invalid_name in ["ab", "bad-name", "nonascii猫", "ABCDEFGHIJKLMNOPQ"] {
        let req = crate::common::request::post()
            .uri("/api/v1/profiles/minecraft")
            .insert_header(common::bearer_header(&access))
            .set_json(serde_json::json!({ "name": invalid_name }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "bad_request");
    }

    // The search below matches UUIDs too: the name has letters no hex UUID contains.
    let min_profile = create_profile!(app, &access, "Xy1");
    let max_profile = create_profile!(app, &access, "ABCDEFGHIJKLMNOP");

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], min_profile);
    assert_eq!(items[0]["name"], "Xy1");
    assert_eq!(items[1]["id"], max_profile);
    assert_eq!(items[1]["name"], "ABCDEFGHIJKLMNOP");

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft?limit=9999")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 100);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft?limit=1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(page_items.len(), 1);
    assert_eq!(page_items[0]["id"], min_profile);
    let profile_cursor_id = body["data"]["next_cursor"]["id"]
        .as_i64()
        .expect("minecraft profile page should expose next cursor id");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/profiles/minecraft?limit=1&after_id={profile_cursor_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(page_items.len(), 1);
    assert_eq!(page_items[0]["id"], max_profile);

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft?query=Xy1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let search_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(search_items.len(), 1);
    assert_eq!(search_items[0]["id"], min_profile);
    assert_eq!(search_items[0]["name"], "Xy1");

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft?query=mnop")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let search_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(search_items[0]["id"], max_profile);

    let uuid_fragment = &min_profile[..12];
    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft?query={uuid_fragment}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    let search_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(search_items[0]["id"], min_profile);

    let long_query = "a".repeat(65);
    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft?query={long_query}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let user_id = body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/users/{user_id}/minecraft-profiles"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let admin_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_items.len(), 2);
    assert_eq!(admin_items[0]["id"], min_profile);
    assert_eq!(admin_items[1]["id"], max_profile);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/users/{user_id}/minecraft-profiles?limit=1"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let admin_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_page_items.len(), 1);
    assert_eq!(admin_page_items[0]["id"], min_profile);
    let admin_profile_cursor_id = body["data"]["next_cursor"]["id"]
        .as_i64()
        .expect("admin user minecraft profile page should expose next cursor id");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/users/{user_id}/minecraft-profiles?limit=1&after_id={admin_profile_cursor_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    let admin_page_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_page_items.len(), 1);
    assert_eq!(admin_page_items[0]["id"], max_profile);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/profiles/minecraft/{min_profile}"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "NewName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert!(!resp.status().is_success());

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items[0]["name"], "Xy1");
}

#[actix_web::test]
async fn minecraft_profile_duplicate_names_are_rejected_until_deleted() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let first_profile = create_profile!(app, &access, "ReusedName");

    let req = crate::common::request::post()
        .uri("/api/v1/profiles/minecraft")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "ReusedName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_taken");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/profiles/minecraft/{first_profile}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::post()
        .uri("/api/v1/profiles/minecraft")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "ReusedName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["name"], "ReusedName");
}

#[actix_web::test]
async fn minecraft_profile_rename_updates_name_and_temporarily_invalidates_bound_tokens() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "RenameOld");
    let login = ygg_login!(app, "admin@example.com", "rename-client");
    validate_ygg_token_status!(app, &login.access_token, "rename-client", 204);

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameNew" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], profile_id);
    assert_eq!(body["data"]["name"], "RenameNew");

    let extras = launcher_session_extras(&state, &login.access_token).await;
    assert!(
        extras.temporarily_invalidated_at.is_some(),
        "bound token should become temporarily invalid after profile rename"
    );

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "rename-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "rename-server"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/refresh")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "rename-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["selectedProfile"]["id"], profile_id);
    assert_eq!(body["selectedProfile"]["name"], "RenameNew");
    let refreshed_access = body["accessToken"].as_str().unwrap().to_string();
    validate_ygg_token_status!(app, &refreshed_access, "rename-client", 204);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let rename_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileRename).await;
    assert_eq!(
        rename_entry.entity_type,
        audit::AuditEntityType::MinecraftProfile
    );
    assert_eq!(rename_entry.entity_name.as_deref(), Some("RenameNew"));
    let details: Value = serde_json::from_str(rename_entry.details.as_ref().unwrap())
        .expect("profile rename audit details should be json");
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["old_profile_name"], "RenameOld");
    assert_eq!(details["new_profile_name"], "RenameNew");
    assert_eq!(details["temporarily_invalidated_token_count"], 1);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=20")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let item = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_profile_rename")
        .expect("profile rename audit entry should be listed");
    assert_eq!(
        item["presentation"]["detail"]["code"],
        "minecraft_profile_renamed"
    );
}

#[actix_web::test]
async fn yggdrasil_profile_name_summary_cache_refreshes_after_rename() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "NameCacheOld");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["NameCacheOld"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], profile_id);
    assert_eq!(body[0]["name"], "NameCacheOld");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "NameCacheNew" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["NameCacheOld"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 0);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/api/profiles/minecraft")
        .set_json(serde_json::json!(["NameCacheNew"]))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], profile_id);
    assert_eq!(body[0]["name"], "NameCacheNew");
}

#[actix_web::test]
async fn minecraft_profile_rename_rejects_invalid_duplicate_missing_and_foreign_profiles() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "RenameOne");
    let second_profile = create_profile!(app, &access, "RenameTwo");
    let user_access = register_user!(
        app,
        "rename-user",
        "rename-user@example.com",
        "password1234"
    );

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{first_profile}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "bad-name" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "bad_request");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{first_profile}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameTwo" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_taken");

    let req = crate::common::request::put()
        .uri("/api/v1/profiles/minecraft/not-a-uuid/name")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameOk" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.uuid_invalid");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{second_profile}/name"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "name": "StolenName" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.not_found");

    let missing_uuid = "00000000000000000000000000000000";
    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{missing_uuid}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "RenameOk" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.not_found");
}

#[actix_web::test]
async fn minecraft_profile_rename_same_name_is_noop_for_tokens() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "SameRename");
    let login = ygg_login!(app, "admin@example.com", "same-rename-client");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/name"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "SameRename" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["id"], profile_id);
    assert_eq!(body["data"]["name"], "SameRename");

    let extras = launcher_session_extras(&state, &login.access_token).await;
    assert!(extras.temporarily_invalidated_at.is_none());
    validate_ygg_token_status!(app, &login.access_token, "same-rename-client", 204);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let rename_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileRename).await;
    let details: Value = serde_json::from_str(rename_entry.details.as_ref().unwrap())
        .expect("profile rename audit details should be json");
    assert_eq!(details["temporarily_invalidated_token_count"], 0);
}

#[actix_web::test]
async fn minecraft_profile_delete_unbinds_textures_keeps_wardrobe_revokes_tokens_and_writes_audit()
{
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "DeleteMe");
    let login = ygg_login!(&app, "admin@example.com", "delete-profile-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let texture_hash = texture_hash_from_property(&textures, "SKIN").to_string();

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert!(body["data"]["items"].as_array().unwrap().is_empty());

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // The binding left with the profile: the texture stays in the wardrobe
    // (unbound and private), so the public byte route now refuses it.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["limit"], 50);
    assert!(body["data"].get("offset").is_none());
    let wardrobe_items = body["data"]["items"].as_array().unwrap();
    assert_eq!(wardrobe_items.len(), 1);
    assert_eq!(wardrobe_items[0]["hash"], texture_hash);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "delete-profile-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let delete_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileDelete).await;
    assert_eq!(
        delete_entry.entity_type,
        audit::AuditEntityType::MinecraftProfile
    );
    assert_eq!(delete_entry.entity_name.as_deref(), Some("DeleteMe"));
    let details: Value = serde_json::from_str(delete_entry.details.as_ref().unwrap())
        .expect("profile delete details should be json");
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["profile_name"], "DeleteMe");
    assert_eq!(details["deleted_texture_count"], 1);
    assert_eq!(details["revoked_token_count"], 1);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs?limit=20")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let item = body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_profile_delete")
        .expect("profile delete audit entry should be listed");
    assert_eq!(
        item["presentation"]["detail"]["code"],
        "minecraft_profile_deleted"
    );
    assert_eq!(item["presentation"]["target"]["code"], "minecraft_profile");
}

#[actix_web::test]
async fn yggdrasil_join_has_joined_and_profile_query_use_cache_session() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/profiles/minecraft")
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
async fn user_ban_yggdrasil_join_scope_blocks_join_without_invalidating_login() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/profiles/minecraft")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "BanJoinUser" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let profile_id = profile_body["data"]["id"].as_str().unwrap().to_string();

    let login = ygg_login!(&app, "admin@example.com", "join-ban-client");
    validate_ygg_token_status!(&app, &login.access_token, "join-ban-client", 204);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/users/1/bans")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "scopes": ["com.astercosm.yggdrasil.capability.yggdrasil.join"],
            "reason": "join policy violation",
            "public_reason": "join disabled by moderation"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let ban_body: Value = test::read_body_json(resp).await;
    let ban_id = ban_body["data"]["id"].as_i64().unwrap();
    assert_eq!(
        ban_body["data"]["scopes"],
        serde_json::json!(["com.astercosm.yggdrasil.capability.yggdrasil.join"])
    );
    assert_eq!(ban_body["data"]["effective"], true);

    validate_ygg_token_status!(&app, &login.access_token, "join-ban-client", 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/minecraftservices/player/attributes")
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let attributes: Value = test::read_body_json(resp).await;
    assert_eq!(
        attributes["privileges"]["multiplayerServer"]["enabled"],
        false
    );
    assert_eq!(attributes["banStatus"]["bannedScopes"]["MULTIPLAYER"], true);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "join-ban-server"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);

    let req = crate::common::request::post()
        .uri(&format!("/api/v1/admin/user-bans/{ban_id}/revoke"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "revoke_note": "appeal accepted" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let revoked_body: Value = test::read_body_json(resp).await;
    assert_eq!(revoked_body["data"]["status"], "revoked");
    assert_eq!(revoked_body["data"]["effective"], false);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/user-bans/{ban_id}/events"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let events_body: Value = test::read_body_json(resp).await;
    let events = events_body["data"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["event_type"], "revoked");
    assert_eq!(events[1]["event_type"], "created");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("127.0.0.1:23456".parse().unwrap())
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "join-ban-server-after-revoke"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn user_ban_texture_upload_scope_blocks_wardrobe_upload_before_temp_or_record_write() {
    let state = setup_yggdrasil().await;
    let temp_runtime_dir = Path::new(&state.config().server.temp_dir).join("_runtime");
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let profile_id = create_profile!(app, &admin_access, "TextureBanUser");

    let existing_skin = png_texture_with_color(64, 64, image::Rgba([12, 34, 56, 255]));
    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &existing_skin);
    assert_eq!(resp.status(), 200);
    let existing_body: Value = test::read_body_json(resp).await;
    let existing_texture_id = existing_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/users/1/bans")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "scopes": ["com.astercosm.yggdrasil.capability.texture.upload"],
            "reason": "upload policy violation",
            "public_reason": "texture upload disabled by moderation"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": existing_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_user_ban_api_error(resp).await;

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{existing_texture_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_user_ban_api_error(resp).await;

    let (content_type, body) = texture_multipart_body(Some("default"), &png_texture(64, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&admin_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_user_ban_api_error(resp).await;

    let texture_count = minecraft_texture::Entity::find()
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(texture_count, 1);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["total"], 1);

    if temp_runtime_dir.exists() {
        let leaked_uploads = fs::read_dir(&temp_runtime_dir)
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("wardrobe-texture-upload-")
            })
            .count();
        assert_eq!(leaked_uploads, 0);
    }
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

/// Stores `private_key_pem` as the signing key, sealed, with its public key when it is a valid
/// key: the pair a rotation stores (the metadata publishes the stored public key).
async fn store_signature_key(state: &aster_yggdrasil::runtime::AppState, private_key_pem: &str) {
    use aster_yggdrasil::services::yggdrasil::signature;
    let sealed = signature::seal_private_key(&common::secret_keys(), private_key_pem)
        .expect("the test signing key should seal");
    common::store_setting(state, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(), &sealed).await;
    if let Ok(public_key_pem) = signature::public_key_pem_from_private_key_pem(private_key_pem) {
        common::store_setting(
            state,
            aster_yggdrasil::config::yggdrasil::YGGDRASIL_SIGNATURE_PUBLIC_KEY.key(),
            &public_key_pem,
        )
        .await;
    }
}

#[actix_web::test]
async fn yggdrasil_has_joined_signs_texture_properties_for_server_validation() {
    let state = common::setup_with_memory_cache().await;
    configure_yggdrasil_public_site_url(&state).await;
    let private_key =
        aster_yggdrasil::services::yggdrasil::signature::generate_private_key_pem(2048)
            .expect("test signature key should generate");
    store_signature_key(&state, &private_key).await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "JoinSkin");
    let login = ygg_login!(&app, "admin@example.com", "has-joined-signed-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let public_key_pem = metadata["signaturePublickey"]
        .as_str()
        .expect("metadata public key should be a string");

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .peer_addr("127.0.0.1:23456".parse().unwrap())
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": profile_id,
            "serverId": "signed-server-hash"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=JoinSkin&serverId=signed-server-hash&ip=127.0.0.1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let joined_body: Value = test::read_body_json(resp).await;
    assert_eq!(joined_body["id"], profile_id);
    assert_eq!(joined_body["name"], "JoinSkin");

    let properties = joined_body["properties"]
        .as_array()
        .expect("hasJoined profile should include properties");
    let textures_property = properties
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let value = textures_property["value"].as_str().unwrap();
    let signature = textures_property["signature"]
        .as_str()
        .expect("textures property should include signature");
    verify_property_signature(public_key_pem, value, signature);

    let uploadable_property = properties
        .iter()
        .find(|property| property["name"] == "uploadableTextures")
        .expect("uploadableTextures property should exist");
    assert_eq!(uploadable_property["value"], "skin,cape");
    let uploadable_signature = uploadable_property["signature"]
        .as_str()
        .expect("uploadableTextures property should include signature");
    verify_property_signature(public_key_pem, "skin,cape", uploadable_signature);
}

#[actix_web::test]
async fn yggdrasil_texture_upload_public_read_profile_property_and_delete_flow() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "SkinUser");
    let login = ygg_login!(&app, "admin@example.com", "texture-client");

    let (content_type, body) = texture_multipart_body_with_name(
        Some("slim"),
        Some("  Wardrobe Jacket  "),
        &png_texture(64, 64),
    );
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures_property = profile_body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(textures_property["value"].as_str().unwrap())
        .expect("textures property should be valid base64");
    let textures: Value =
        serde_json::from_slice(&decoded).expect("textures property should be valid json");
    assert_eq!(textures["profileId"], profile_id);
    assert_eq!(textures["profileName"], "SkinUser");
    assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");
    let texture_url = textures["textures"]["SKIN"]["url"].as_str().unwrap();
    assert!(texture_url.starts_with("http://localhost/api/yggdrasil/textures/"));
    let texture_hash = texture_url
        .rsplit('/')
        .next()
        .expect("texture url should end with hash");
    assert_eq!(texture_hash.len(), 64);

    let texture_path = texture_url
        .strip_prefix("http://localhost")
        .expect("test texture URL should use configured public_site_url origin");
    let req = crate::common::request::get().uri(texture_path).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    assert_eq!(
        resp.headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400, immutable")
    );
    let body = test::read_body(resp).await;
    assert!(!body.is_empty());

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);
    assert_default_skin_textures(&textures, &profile_id, "SkinUser");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let upload_entry = audit_entry(&state, audit::AuditAction::MinecraftTextureUpload).await;
    assert_eq!(
        upload_entry.entity_type,
        audit::AuditEntityType::MinecraftTexture
    );
    let upload_details: Value = serde_json::from_str(upload_entry.details.as_ref().unwrap())
        .expect("texture upload details should be json");
    assert_eq!(upload_details["texture_type"], "skin");
    assert_eq!(upload_details["texture_model"], "slim");
    assert_eq!(upload_details["texture_hash"], texture_hash);
    let delete_entry = audit_entry(&state, audit::AuditAction::MinecraftTextureDelete).await;
    assert_eq!(
        delete_entry.entity_type,
        audit::AuditEntityType::MinecraftTexture
    );
    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let audit_body: Value = test::read_body_json(resp).await;
    let delete_presentation = audit_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_texture_delete")
        .and_then(|item| item.get("presentation"))
        .expect("delete audit presentation should exist");
    assert_eq!(
        delete_presentation["detail"]["code"],
        "minecraft_texture_deleted"
    );
}

#[actix_web::test]
async fn yggdrasil_uploaded_texture_property_can_use_public_object_storage_url() {
    let state = setup_yggdrasil().await;
    common::store_setting(
        &state,
        YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.key(),
        "https://cdn.example.test/env/production/textures",
    )
    .await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CdnSkinUser");
    let login = ygg_login!(&app, "admin@example.com", "cdn-texture-client");

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let skin_domains = metadata["skinDomains"]
        .as_array()
        .expect("skinDomains should be an array");
    assert!(
        skin_domains.iter().any(|domain| domain == ".minecraft.net"),
        "metadata should keep default Minecraft skin domains"
    );
    assert!(
        skin_domains.iter().any(|domain| domain == ".mojang.com"),
        "metadata should keep default Mojang skin domains"
    );
    assert!(
        skin_domains
            .iter()
            .any(|domain| domain == "cdn.example.test"),
        "metadata should include the CDN host so authlib-injector accepts uploaded texture URLs"
    );
    assert!(
        !skin_domains
            .iter()
            .any(|domain| domain == "cdn.example.test/env/production/textures"),
        "skinDomains must contain only host rules, not CDN paths"
    );

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);
    let texture_url = textures["textures"]["SKIN"]["url"].as_str().unwrap();
    let key = texture_url
        .strip_prefix("https://cdn.example.test/env/production/textures/")
        .unwrap();
    let parts = key.split('/').collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], &parts[1][..2]);
    assert_eq!(parts[1].len(), 64);
    assert_eq!(parts[2].strip_suffix(".png").unwrap().len(), 32);
    assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");

    let default_profile_id = create_profile!(&app, &access, "CdnDefaultUser");
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{default_profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let default_textures = decode_textures_property(&profile_body);
    assert!(
        default_textures["textures"]["SKIN"]["url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/api/yggdrasil/textures/")
    );
}

#[actix_web::test]
async fn yggdrasil_startup_generates_persistent_signature_key_once() {
    let state = setup_yggdrasil().await;

    let stored = state
        .system_config()
        .find(YGGDRASIL_SIGNATURE_PRIVATE_KEY.key())
        .await
        .expect("signature key config query should succeed")
        .expect("signature key config should exist");

    assert!(
        !stored.value.contains("PRIVATE KEY"),
        "the signing key is stored sealed"
    );
    assert_eq!(
        YGGDRASIL_SIGNATURE_PRIVATE_KEY
            .read(&**state.runtime_config().values())
            .expect("the runtime signature key should read")
            .to_string(),
        stored.value
    );
}

#[actix_web::test]
async fn yggdrasil_profile_textures_are_signed_with_persistent_runtime_key() {
    let state = setup_yggdrasil().await;
    let private_key =
        aster_yggdrasil::services::yggdrasil::signature::generate_private_key_pem(2048)
            .expect("test signature key should generate");
    store_signature_key(&state, &private_key).await;
    common::store_setting(
        &state,
        YGGDRASIL_PUBLIC_BASE_URL.key(),
        r#"["https://skin.example.test/yggdrasil","https://fallback.example.test"]"#,
    )
    .await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "SignedSkin");
    let login = ygg_login!(&app, "admin@example.com", "signed-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let public_key_pem = metadata["signaturePublickey"]
        .as_str()
        .expect("metadata public key should be a string");
    assert!(public_key_pem.contains("BEGIN PUBLIC KEY"));

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=false"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures_property = profile_body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let value = textures_property["value"].as_str().unwrap();
    let signature = textures_property["signature"]
        .as_str()
        .expect("textures property should include signature");
    let textures = decode_textures_property(&profile_body);
    assert!(
        textures["textures"]["SKIN"]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://skin.example.test/yggdrasil/textures/")
    );

    verify_property_signature(public_key_pem, value, signature);
}

#[actix_web::test]
async fn yggdrasil_profile_textures_unsigned_queries_omit_signature() {
    let state = setup_yggdrasil().await;
    let private_key =
        aster_yggdrasil::services::yggdrasil::signature::generate_private_key_pem(2048)
            .expect("test signature key should generate");
    store_signature_key(&state, &private_key).await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "UnsignedSkin");
    let login = ygg_login!(&app, "admin@example.com", "unsigned-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    for uri in [
        format!("/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"),
        format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=true"
        ),
    ] {
        let req = crate::common::request::get().uri(&uri).to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let profile_body: Value = test::read_body_json(resp).await;
        let textures_property = profile_body["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|property| property["name"] == "textures")
            .expect("textures property should exist");
        assert!(
            textures_property.get("signature").is_none()
                || textures_property["signature"].is_null()
        );
    }
}

#[actix_web::test]
async fn yggdrasil_profile_textures_invalid_runtime_key_returns_protocol_error() {
    let state = setup_yggdrasil().await;
    store_signature_key(&state, "not a pem").await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "BrokenKeySkin");
    let login = ygg_login!(&app, "admin@example.com", "broken-key-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}?unsigned=false"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    // The unusable signing key is an internal error: #257 redacts its detail from the
    // protocol body (the operator reads it in the server log), so the launcher sees the
    // canonical text.
    assert_ygg_error(resp, 500, "InternalServerError", "Internal server error.").await;
}

#[actix_web::test]
async fn yggdrasil_invalid_public_base_urls_are_refused_and_textures_use_the_public_site_url() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    // The typed setting refuses invalid entries when it is written, so the texture URLs keep
    // using the public site URL.
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/config/{}",
            YGGDRASIL_PUBLIC_BASE_URL.key()
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({
            "value": ["ftp://invalid.example.test", "not-a-url", ""]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "bad_request");

    let profile_id = create_profile!(&app, &access, "RelativeSkin");
    let login = ygg_login!(&app, "admin@example.com", "relative-texture-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);

    assert!(
        textures["textures"]["SKIN"]["url"]
            .as_str()
            .unwrap()
            .starts_with("http://localhost/api/yggdrasil/textures/")
    );
}

#[actix_web::test]
async fn yggdrasil_profile_textures_require_public_url_configuration() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "MissingUrlSkin");
    let login = ygg_login!(
        &app,
        "admin@example.com",
        "missing-public-url-texture-client"
    );

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    // The missing-public-URL refusal is an internal error: #257 redacts its detail from the
    // protocol body (the operator reads it in the server log), so the launcher sees the
    // canonical text.
    assert_ygg_error(resp, 500, "InternalServerError", "Internal server error.").await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_invalid_png_dimensions() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "BadSkin");
    let login = ygg_login!(&app, "admin@example.com", "bad-texture-client");

    let (content_type, body) = texture_multipart_body(None, &png_texture(63, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid skin texture dimensions",
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png_texture(22, 17));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid skin texture dimensions",
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/cape"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid cape texture dimensions",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_streams_over_runtime_size_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "LargeSkin");
    let login = ygg_login!(&app, "admin@example.com", "large-texture-client");
    let png = png_texture(64, 64);
    let max_upload_bytes =
        aster_forge_utils::numbers::usize_to_u64(png.len(), "test png size").unwrap() - 1;
    common::store_setting(
        &state,
        YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.key(),
        &max_upload_bytes.to_string(),
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png);
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Texture upload exceeds",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_png_header_over_runtime_pixel_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "BombSkin");
    let login = ygg_login!(&app, "admin@example.com", "pixel-limit-client");
    common::store_setting(
        &state,
        YGGDRASIL_MAX_TEXTURE_PIXELS.key(),
        &(64 * 64 - 1).to_string(),
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "texture dimensions exceed",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_rejects_auth_profile_and_multipart_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "EdgeSkin");
    let login = ygg_login!(&app, "admin@example.com", "edge-client");
    let other_profile_id = create_profile!(&app, &access, "OtherSkin");

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Content-Type", content_type.clone()))
        .set_payload(body.clone())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 401, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{other_profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type.clone()))
        .set_payload(body.clone())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        403,
        "ForbiddenOperationException",
        "Profile does not belong",
    )
    .await;

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/elytra"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type.clone()))
        .set_payload(body.clone())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Invalid texture type",
    )
    .await;

    let (text_content_type, text_body) =
        texture_multipart_body_with_file_content_type(None, &png_texture(64, 64), "text/plain");
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", text_content_type))
        .set_payload(text_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Texture file must be image/png",
    )
    .await;

    let (missing_file_content_type, missing_file_body) = texture_multipart_body_without_file();
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", missing_file_content_type))
        .set_payload(missing_file_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "Texture upload file is missing",
    )
    .await;

    let (bad_model_content_type, bad_model_body) =
        texture_multipart_body(Some("wide"), &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", bad_model_content_type))
        .set_payload(bad_model_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 400, "IllegalArgumentException", "Invalid skin model").await;

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 401, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::delete()
        .uri("/api/yggdrasil/api/user/profile/not-a-uuid/skin")
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "uuid must be a 32-character unsigned hexadecimal UUID",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_profile_without_skin_gets_embedded_default_skin_property() {
    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let admin = common::accounts::account_by_identifier(&state, "admin@example.com")
        .await
        .expect("admin should exist");
    let steve_profile = minecraft_profile_repo::create(
        state.writer_db(),
        admin.id(),
        "00000000000000000000000000000000",
        "DefaultSteve",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .expect("fixed Steve profile should create");
    let alex_profile = minecraft_profile_repo::create(
        state.writer_db(),
        admin.id(),
        "00000000000000000000000000000001",
        "DefaultAlex",
        MinecraftTextureModel::Default,
        "skin,cape",
        now,
    )
    .await
    .expect("fixed Alex profile should create");

    for (profile, expected_name, expected_hash) in [
        (&steve_profile, "DefaultSteve", DEFAULT_STEVE_SKIN_HASH),
        (&alex_profile, "DefaultAlex", DEFAULT_ALEX_SKIN_HASH),
    ] {
        let req = crate::common::request::get()
            .uri(&format!(
                "/api/yggdrasil/sessionserver/session/minecraft/profile/{}",
                profile.uuid
            ))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let profile_body: Value = test::read_body_json(resp).await;
        let textures = decode_textures_property(&profile_body);
        let actual_hash = assert_default_skin_textures(&textures, &profile.uuid, expected_name);
        assert_eq!(actual_hash, expected_hash);
        assert!(textures["textures"].get("CAPE").is_none());

        let req = crate::common::request::get()
            .uri(&format!(
                "/api/v1/profiles/minecraft/{}/textures",
                profile.uuid
            ))
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let items = body["data"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_default_skin_metadata(&items[0], &profile.uuid, expected_name, expected_hash);

        let req = crate::common::request::get()
            .uri(&format!(
                "/api/v1/admin/minecraft-profiles/{}/textures",
                profile.uuid
            ))
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let items = body["data"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_default_skin_metadata(&items[0], &profile.uuid, expected_name, expected_hash);
    }
}

#[actix_web::test]
async fn yggdrasil_existing_skin_is_not_overwritten_by_default_skin() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CustomSkin");
    let login = ygg_login!(&app, "admin@example.com", "custom-skin-client");

    let skin = png_texture_with_color(64, 64, image::Rgba([9, 18, 27, 255]));
    let resp = upload_texture_req!(app, &login.access_token, &profile_id, "skin", None, &skin);
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let skin_hash = texture_hash_from_property(&textures, "SKIN");

    assert_ne!(skin_hash, DEFAULT_STEVE_SKIN_HASH);
    assert_ne!(skin_hash, DEFAULT_ALEX_SKIN_HASH);
    assert_eq!(textures["textures"].as_object().unwrap().len(), 1);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/textures"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["hash"], skin_hash);
    assert_eq!(items[0]["source"], "bound");
}

#[actix_web::test]
async fn yggdrasil_profile_property_cache_refreshes_after_texture_upload_and_delete() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CacheSkin");
    let login = ygg_login!(&app, "admin@example.com", "cache-skin-client");

    let initial_textures = profile_textures!(app, &profile_id);
    let default_hash = assert_default_skin_textures(&initial_textures, &profile_id, "CacheSkin");

    let skin = png_texture_with_color(64, 64, image::Rgba([123, 45, 67, 255]));
    let resp = upload_texture_req!(app, &login.access_token, &profile_id, "skin", None, &skin);
    assert_eq!(resp.status(), 204);
    let uploaded_hash = sha256_hex(&skin);
    assert_ne!(uploaded_hash, default_hash);

    let uploaded_textures = profile_textures!(app, &profile_id);
    assert_eq!(
        texture_hash_from_property(&uploaded_textures, "SKIN"),
        uploaded_hash
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let deleted_textures = profile_textures!(app, &profile_id);
    let restored_default_hash =
        assert_default_skin_textures(&deleted_textures, &profile_id, "CacheSkin");
    assert_eq!(restored_default_hash, default_hash);
}

#[actix_web::test]
async fn yggdrasil_profile_property_cache_refreshes_after_bound_wardrobe_model_update() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CacheModel");

    let skin = png_texture_with_color(64, 64, image::Rgba([41, 42, 43, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("slim"), &skin);
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let wardrobe_texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let wardrobe_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": wardrobe_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let cached_textures = profile_textures!(app, &profile_id);
    assert_eq!(
        texture_hash_from_property(&cached_textures, "SKIN"),
        wardrobe_hash
    );
    assert_eq!(
        cached_textures["textures"]["SKIN"]["metadata"]["model"],
        "slim"
    );

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{wardrobe_texture_id}"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_model": "default" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let refreshed_textures = profile_textures!(app, &profile_id);
    assert_eq!(
        texture_hash_from_property(&refreshed_textures, "SKIN"),
        wardrobe_hash
    );
    assert!(
        refreshed_textures["textures"]["SKIN"]
            .get("metadata")
            .is_none()
            || refreshed_textures["textures"]["SKIN"]["metadata"].is_null(),
        "default skin model should not retain stale slim metadata"
    );
}

#[actix_web::test]
async fn texture_preview_responses_support_etag_revalidation() {
    // Isolated storage: concurrent test processes share nothing, so a 202
    // cold-cache start is deterministic without touching shared preview
    // objects that other processes may be reading.
    let (state, _storage_guard) = setup_yggdrasil_with_isolated_storage().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "PreviewCache");
    let login = ygg_login!(&app, "admin@example.com", "preview-cache-client");

    let skin = png_texture_with_color(64, 64, image::Rgba([12, 34, 56, 255]));
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        Some("slim"),
        &skin
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/textures"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let preview_url = body["data"][0]["preview_url"]
        .as_str()
        .expect("skin metadata should include preview url")
        .to_string();
    assert!(preview_url.starts_with("/api/v1/texture-previews/"));

    // Cold cache: the preview generation is enqueued and the endpoint answers
    // 202 with Retry-After; the worker-side dispatch renders it.
    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202);
    assert_eq!(
        resp.headers()
            .get("Retry-After")
            .and_then(|value| value.to_str().ok()),
        Some("2")
    );

    assert_eq!(
        common::run_due_tasks(&state).await,
        1,
        "the preview task should run"
    );

    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400, immutable")
    );
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("texture preview response should include etag")
        .to_owned();
    let bytes = test::read_body(resp).await;
    image::load_from_memory(&bytes).expect("texture preview should decode as png");

    let req = crate::common::request::get()
        .uri(&preview_url)
        .insert_header((header::IF_NONE_MATCH, etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);
    assert_eq!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("public, max-age=86400, immutable")
    );
}

#[actix_web::test]
async fn yggdrasil_cape_only_profile_keeps_cape_and_adds_default_skin() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CapeOnly");
    let login = ygg_login!(&app, "admin@example.com", "cape-only-client");

    let cape = png_texture_with_color(64, 32, image::Rgba([44, 55, 66, 255]));
    let resp = upload_texture_req!(app, &login.access_token, &profile_id, "cape", None, &cape);
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let cape_hash = texture_hash_from_property(&textures, "CAPE");
    let default_hash = assert_default_skin_textures(&textures, &profile_id, "CapeOnly");

    assert_ne!(cape_hash, default_hash);
    assert!(textures["textures"]["CAPE"]["url"].as_str().is_some());
    assert_eq!(textures["textures"].as_object().unwrap().len(), 2);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/textures"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let skin = items
        .iter()
        .find(|item| item["texture_type"] == "skin")
        .expect("default skin metadata should be listed");
    assert_default_skin_metadata(skin, &profile_id, "CapeOnly", default_hash);
    let cape = items
        .iter()
        .find(|item| item["texture_type"] == "cape")
        .expect("cape metadata should be listed");
    assert_eq!(cape["hash"], cape_hash);
    assert_eq!(cape["source"], "bound");
}

#[actix_web::test]
async fn yggdrasil_embedded_default_skin_downloads_and_unknown_hashes_stay_404() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    for hash in [DEFAULT_STEVE_SKIN_HASH, DEFAULT_ALEX_SKIN_HASH] {
        let req = crate::common::request::get()
            .uri(&format!("/api/yggdrasil/textures/{hash}"))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("public, max-age=86400, immutable")
        );
        let etag = resp
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .expect("embedded default skin response should include etag")
            .to_owned();
        let body = test::read_body(resp).await;
        assert_eq!(sha256_hex(&body), hash);
        image::load_from_memory(&body).expect("embedded default skin should decode");

        let req = crate::common::request::get()
            .uri(&format!("/api/yggdrasil/textures/{hash}"))
            .insert_header((header::IF_NONE_MATCH, etag))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 304);
    }

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/not-a-valid-hash")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn yggdrasil_texture_blob_cache_invalidates_after_wardrobe_delete() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let skin = png_texture_with_color(64, 64, image::Rgba([91, 92, 93, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &skin);
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let texture_id = body["data"]["id"].as_i64().unwrap();
    let texture_hash = body["data"]["hash"].as_str().unwrap().to_string();

    // Bind first: an unbound private hash would be refused outright, and this
    // test pins the serving-to-gone transition of a worn texture.
    let profile_id = create_profile!(app, &access, "CacheDelWearer");
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(sha256_hex(&test::read_body(resp).await), texture_hash);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn yggdrasil_default_skin_property_requires_public_texture_url_configuration() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "NoUrlDefault");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    // Same redaction as the uploaded-texture path above: the canonical internal text only.
    assert_ygg_error(resp, 500, "InternalServerError", "Internal server error.").await;
}

#[actix_web::test]
async fn yggdrasil_texture_upload_obeys_runtime_upload_switches() {
    let state = setup_yggdrasil().await;
    common::store_setting(
        &state,
        aster_yggdrasil::config::yggdrasil::YGGDRASIL_ALLOW_SKIN_UPLOAD.key(),
        "false",
    )
    .await;

    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "NoUpload");
    let login = ygg_login!(&app, "admin@example.com", "no-upload-client");

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(
        resp,
        403,
        "ForbiddenOperationException",
        "Texture upload is disabled",
    )
    .await;
}

#[actix_web::test]
async fn yggdrasil_texture_cape_and_reupload_upsert_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "CapeUser");
    let login = ygg_login!(&app, "admin@example.com", "cape-client");

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "cape",
        None,
        &png_texture(22, 17)
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    assert_eq!(
        textures["textures"]["CAPE"]["metadata"],
        Value::Null,
        "cape should not emit skin model metadata"
    );
    assert!(textures["textures"]["CAPE"]["url"].as_str().is_some());
    let cape_hash = texture_hash_from_property(&textures, "CAPE").to_string();

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/textures"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata_body: Value = test::read_body_json(resp).await;
    let cape_metadata = metadata_body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["texture_type"] == "cape")
        .expect("cape metadata should be listed");
    assert_eq!(cape_metadata["hash"], cape_hash);
    assert_eq!(cape_metadata["width"], 64);
    assert_eq!(cape_metadata["height"], 32);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{cape_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body = test::read_body(resp).await;
    let decoded_cape = image::load_from_memory(&body)
        .expect("served cape should decode")
        .to_rgba8();
    assert_eq!(decoded_cape.dimensions(), (64, 32));
    assert_eq!(
        *decoded_cape.get_pixel(0, 0),
        image::Rgba([128, 64, 32, 255])
    );
    assert_eq!(
        *decoded_cape.get_pixel(21, 16),
        image::Rgba([128, 64, 32, 255])
    );
    assert_eq!(*decoded_cape.get_pixel(22, 17), image::Rgba([0, 0, 0, 0]));
    assert_eq!(*decoded_cape.get_pixel(63, 31), image::Rgba([0, 0, 0, 0]));

    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "cape",
        None,
        &png_texture(23, 17)
    );
    assert_ygg_error(
        resp,
        400,
        "IllegalArgumentException",
        "invalid cape texture dimensions",
    )
    .await;

    let first_skin = png_texture(64, 32);
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &first_skin
    );
    assert_eq!(resp.status(), 204);
    let first = profile_textures!(app, &profile_id);
    let first_hash = texture_hash_from_property(&first, "SKIN");

    let second_skin = png_texture_with_color(64, 64, image::Rgba([1, 2, 3, 255]));
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &second_skin
    );
    assert_eq!(resp.status(), 204);
    let second = profile_textures!(app, &profile_id);
    let second_hash = texture_hash_from_property(&second, "SKIN");
    assert_ne!(first_hash, second_hash);

    let non_wardrobe_texture_count = minecraft_texture::Entity::find()
        .filter(minecraft_texture::Column::UserId.is_not_null())
        .filter(
            minecraft_texture::Column::Id.not_in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(non_wardrobe_texture_count, 0);
    let wardrobe_texture_count = minecraft_texture::Entity::find()
        .filter(minecraft_texture::Column::UserId.is_not_null())
        .filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(wardrobe_texture_count, 3);
    let profile_texture_count = minecraft_profile_texture::Entity::find()
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(profile_texture_count, 2);

    // The slot moved to the reupload: the previous skin stays collected but
    // loses its binding, so its hash is no longer served.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{first_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{profile_id}/skin"
        ))
        .insert_header(("Authorization", format!("Bearer {}", login.access_token)))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/not-a-valid-hash")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/textures/0000000000000000000000000000000000000000000000000000000000000000")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn yggdrasil_shared_texture_blob_cleanup_keeps_referenced_hashes() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "SharedOne");
    let second_profile = create_profile!(app, &access, "SharedTwo");
    let first_login = ygg_login_selected!(app, "shared-one", first_profile.as_str(), "SharedOne");
    let second_login = ygg_login_selected!(app, "shared-two", second_profile.as_str(), "SharedTwo");

    let shared_skin = png_texture_with_color(64, 64, image::Rgba([11, 22, 33, 255]));
    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        None,
        &shared_skin
    );
    assert_eq!(resp.status(), 204);
    let resp = upload_texture_req!(
        app,
        &second_login.access_token,
        &second_profile,
        "skin",
        None,
        &shared_skin
    );
    assert_eq!(resp.status(), 204);

    let first_textures = profile_textures!(app, &first_profile);
    let second_textures = profile_textures!(app, &second_profile);
    let shared_hash = texture_hash_from_property(&first_textures, "SKIN").to_string();
    assert_eq!(
        shared_hash,
        texture_hash_from_property(&second_textures, "SKIN")
    );

    let replacement_skin = png_texture_with_color(64, 64, image::Rgba([44, 55, 66, 255]));
    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        None,
        &replacement_skin
    );
    assert_eq!(resp.status(), 204);
    let first_textures = profile_textures!(app, &first_profile);
    let replacement_hash = texture_hash_from_property(&first_textures, "SKIN").to_string();
    assert_ne!(shared_hash, replacement_hash);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{second_profile}/skin"
        ))
        .insert_header((
            "Authorization",
            format!("Bearer {}", second_login.access_token),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // The second profile's unbind released the shared hash's last binding:
    // the content stays collected but is no longer served.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{replacement_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{first_profile}/skin"
        ))
        .insert_header((
            "Authorization",
            format!("Bearer {}", first_login.access_token),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // With the first profile's skin gone too, the replacement hash has no
    // consumption grant left either.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{replacement_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn yggdrasil_launcher_upload_registers_and_deduplicates_wardrobe_textures() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "LauncherWardOne");
    let second_profile = create_profile!(app, &access, "LauncherWardTwo");
    let first_login = ygg_login_selected!(
        app,
        "launcher-ward-one",
        first_profile.as_str(),
        "LauncherWardOne"
    );
    let second_login = ygg_login_selected!(
        app,
        "launcher-ward-two",
        second_profile.as_str(),
        "LauncherWardTwo"
    );
    let skin = png_texture_with_color(64, 64, image::Rgba([91, 92, 93, 255]));

    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        Some("slim"),
        &skin
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let wardrobe_id = items[0]["id"].as_i64().unwrap();
    let wardrobe_hash = items[0]["hash"].as_str().unwrap().to_string();
    assert_eq!(items[0]["texture_type"], "skin");
    assert_eq!(items[0]["texture_model"], "slim");
    assert_eq!(items[0]["visibility"], "private");

    let resp = upload_texture_req!(
        app,
        &second_login.access_token,
        &second_profile,
        "skin",
        Some("slim"),
        &skin
    );
    assert_eq!(resp.status(), 204);
    let second_textures = profile_textures!(app, &second_profile);
    assert_eq!(
        texture_hash_from_property(&second_textures, "SKIN"),
        wardrobe_hash
    );
    assert_eq!(
        second_textures["textures"]["SKIN"]["metadata"]["model"],
        "slim"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], wardrobe_id);

    let texture_rows = minecraft_texture::Entity::find()
        .filter(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .and_where(texture_blob::Column::Hash.eq(&wardrobe_hash))
                    .to_owned(),
            ),
        )
        .filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(texture_rows, 1);
    let binding_count = minecraft_profile_texture::Entity::find()
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(binding_count, 2);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/yggdrasil/api/user/profile/{first_profile}/skin"
        ))
        .insert_header((
            "Authorization",
            format!("Bearer {}", first_login.access_token),
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{wardrobe_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{wardrobe_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{second_profile}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&body);
    assert_default_skin_textures(&textures, &second_profile, "LauncherWardTwo");
}

#[actix_web::test]
async fn launcher_upload_wardrobe_dedupe_keeps_model_and_user_boundaries() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let admin_profile = create_profile!(app, &admin_access, "BoundaryAdmin");
    let admin_login = ygg_login!(app, "admin@example.com", "boundary-admin");

    let user_access = register_user!(
        app,
        "boundary-user",
        "boundary-user@example.com",
        "password1234"
    );
    let user_profile = create_profile!(app, &user_access, "BoundaryUser");
    let user_login = ygg_login!(app, "boundary-user@example.com", "boundary-user");

    let skin = png_texture_with_color(64, 64, image::Rgba([12, 34, 56, 255]));
    for model in [Some("default"), Some("slim")] {
        let resp = upload_texture_req!(
            app,
            &admin_login.access_token,
            &admin_profile,
            "skin",
            model,
            &skin
        );
        assert_eq!(resp.status(), 204);
    }
    let resp = upload_texture_req!(
        app,
        &user_login.access_token,
        &user_profile,
        "skin",
        Some("default"),
        &skin
    );
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_body: Value = test::read_body_json(resp).await;
    let admin_items = admin_body["data"]["items"].as_array().unwrap();
    assert_eq!(admin_items.len(), 2);
    assert!(
        admin_items
            .iter()
            .any(|item| item["texture_model"] == "default")
    );
    assert!(
        admin_items
            .iter()
            .any(|item| item["texture_model"] == "slim")
    );
    let shared_hash = admin_items[0]["hash"].as_str().unwrap().to_string();
    assert!(admin_items.iter().all(|item| item["hash"] == shared_hash));

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures?limit=1")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let cursor_page_body: Value = test::read_body_json(resp).await;
    let first_cursor_items = cursor_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(first_cursor_items.len(), 1);
    let first_cursor_id = first_cursor_items[0]["id"].as_i64().unwrap();
    let cursor = &cursor_page_body["data"]["next_cursor"];
    assert!(
        cursor.is_object(),
        "first cursor page should expose next_cursor"
    );
    let cursor_value = cursor["value"].as_str().unwrap();
    let cursor_id = cursor["id"].as_i64().unwrap();

    let cursor_uri = format!(
        "/api/v1/wardrobe/textures?limit=1&after_updated_at={}&after_id={}",
        urlencoding::encode(cursor_value),
        cursor_id
    );
    let req = crate::common::request::get()
        .uri(&cursor_uri)
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let second_cursor_page_body: Value = test::read_body_json(resp).await;
    let second_cursor_items = second_cursor_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(second_cursor_items.len(), 1);
    assert_ne!(
        second_cursor_items[0]["id"].as_i64().unwrap(),
        first_cursor_id
    );
    assert!(second_cursor_page_body["data"]["next_cursor"].is_null());

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let user_body: Value = test::read_body_json(resp).await;
    let user_items = user_body["data"]["items"].as_array().unwrap();
    assert_eq!(user_items.len(), 1);
    assert_eq!(user_items[0]["hash"], shared_hash);
    assert_eq!(user_items[0]["texture_model"], "default");

    let all_wardrobe_rows = minecraft_texture::Entity::find()
        .filter(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .and_where(texture_blob::Column::Hash.eq(&shared_hash))
                    .to_owned(),
            ),
        )
        .filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(all_wardrobe_rows, 3);
}

#[actix_web::test]
async fn wardrobe_texture_list_filters_by_type_keyword_pagination_and_user_scope() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "wardrobe-filter",
        "wardrobe-filter-user@example.com",
        "password1234"
    );

    let default_skin = png_texture_with_color(64, 64, image::Rgba([201, 40, 51, 255]));
    let slim_skin = png_texture_with_color(64, 64, image::Rgba([52, 151, 88, 255]));
    let cape = png_texture_with_color(22, 17, image::Rgba([42, 82, 212, 255]));
    let other_user_skin = png_texture_with_color(64, 64, image::Rgba([11, 12, 13, 255]));

    let resp =
        upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("default"), &default_skin);
    assert_eq!(resp.status(), 200);
    let default_body: Value = test::read_body_json(resp).await;
    let default_id = default_body["data"]["id"].as_i64().unwrap();
    let default_hash = default_body["data"]["hash"].as_str().unwrap().to_string();

    let resp = upload_wardrobe_texture_req!(app, &admin_access, "skin", Some("slim"), &slim_skin);
    assert_eq!(resp.status(), 200);
    let slim_body: Value = test::read_body_json(resp).await;
    let slim_id = slim_body["data"]["id"].as_i64().unwrap();
    let slim_hash = slim_body["data"]["hash"].as_str().unwrap().to_string();

    let resp = upload_wardrobe_texture_req!(app, &admin_access, "cape", Some("slim"), &cape);
    assert_eq!(resp.status(), 200);
    let cape_body: Value = test::read_body_json(resp).await;
    let cape_id = cape_body["data"]["id"].as_i64().unwrap();
    let cape_hash = cape_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(cape_body["data"]["texture_model"], "default");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{cape_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let cape_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(cape_update_body["data"]["texture_model"], "default");

    let resp =
        upload_wardrobe_texture_req!(app, &user_access, "skin", Some("default"), &other_user_skin);
    assert_eq!(resp.status(), 200);

    let resp =
        list_wardrobe_textures_req!(app, &admin_access, "/api/v1/wardrobe/textures?limit=100");
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 3);
    assert_eq!(body["data"]["items"].as_array().unwrap().len(), 3);

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/wardrobe/textures?texture_type=skin"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| item["texture_type"] == "skin"));

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/wardrobe/textures?texture_type=cape"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], cape_id);
    assert_eq!(items[0]["hash"], cape_hash);

    let hash_query = format!("/api/v1/wardrobe/textures?keyword={}", &default_hash[..16]);
    let resp = list_wardrobe_textures_req!(app, &admin_access, &hash_query);
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], default_id);

    let resp =
        list_wardrobe_textures_req!(app, &admin_access, "/api/v1/wardrobe/textures?keyword=slim");
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], slim_id);
    assert_eq!(items[0]["hash"], slim_hash);
    assert_eq!(items[0]["texture_model"], "slim");

    let resp =
        list_wardrobe_textures_req!(app, &admin_access, "/api/v1/wardrobe/textures?keyword=skin");
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 2);
    assert!(items.iter().all(|item| item["texture_type"] == "skin"));

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/wardrobe/textures?texture_type=skin&keyword=default"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(items[0]["id"], default_id);
    assert_eq!(items[0]["texture_model"], "default");

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/wardrobe/textures?texture_type=skin&keyword=%20%20"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 2);

    let resp = list_wardrobe_textures_req!(
        app,
        &admin_access,
        "/api/v1/wardrobe/textures?texture_type=skin&limit=1"
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["texture_type"], "skin");
    let next_cursor = &body["data"]["next_cursor"];
    let cursor_value = next_cursor["value"]
        .as_str()
        .expect("wardrobe texture page should expose next cursor value");
    let cursor_id = next_cursor["id"]
        .as_i64()
        .expect("wardrobe texture page should expose next cursor id");

    let cursor_uri = format!(
        "/api/v1/wardrobe/textures?texture_type=skin&limit=1&after_updated_at={}&after_id={}",
        urlencoding::encode(cursor_value),
        cursor_id
    );
    let resp = list_wardrobe_textures_req!(app, &admin_access, cursor_uri.as_str());
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["limit"], 1);
    assert!(body["data"].get("offset").is_none());
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["texture_type"], "skin");

    let resp =
        list_wardrobe_textures_req!(app, &user_access, "/api/v1/wardrobe/textures?keyword=skin");
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"]["items"].as_array().unwrap();
    assert_eq!(body["data"]["total"], 1);
    assert_ne!(items[0]["id"], default_id);
    assert_ne!(items[0]["id"], slim_id);
    assert_ne!(items[0]["id"], cape_id);
}

#[actix_web::test]
async fn wardrobe_texture_list_filter_rejects_invalid_query_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let resp = list_wardrobe_textures_req!(
        app,
        &access,
        "/api/v1/wardrobe/textures?texture_type=elytra"
    );
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "request.malformed");

    let long_keyword = "a".repeat(97);
    let uri = format!("/api/v1/wardrobe/textures?keyword={long_keyword}");
    let resp = list_wardrobe_textures_req!(app, &access, &uri);
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "bad_request");
}

#[actix_web::test]
async fn wardrobe_texture_names_and_admin_tags_support_user_binding_and_filters() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "wardrobe-tags",
        "wardrobe-tags-user@example.com",
        "password1234"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "name": "User Made",
            "color": "#111111"
        }))
        .to_request();
    assert_service_status!(app, req, 403);

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "  Classic  ",
            "color": "#AABBCC",
            "sort_order": 20
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let classic_body: Value = test::read_body_json(resp).await;
    let classic_id = classic_body["data"]["id"].as_i64().unwrap();
    assert_eq!(classic_body["data"]["name"], "Classic");
    assert_eq!(classic_body["data"]["color"], "#aabbcc");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Event",
            "color": "#334455",
            "sort_order": 10
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let event_body: Value = test::read_body_json(resp).await;
    let event_id = event_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/tags")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(tags_body["data"]["total"], 2);
    assert_eq!(tags_body["data"]["limit"], 30);
    assert!(tags_body["data"].get("offset").is_none());
    assert!(tags_body["data"]["next_cursor"].is_null());
    let tags = tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0]["id"], event_id);
    assert_eq!(tags[1]["id"], classic_id);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/tags?limit=30&keyword=cla")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let filtered_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(filtered_tags_body["data"]["total"], 1);
    assert_eq!(filtered_tags_body["data"]["limit"], 30);
    assert!(filtered_tags_body["data"].get("offset").is_none());
    let filtered_tags = filtered_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(filtered_tags.len(), 1);
    assert_eq!(filtered_tags[0]["id"], classic_id);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/tags?limit=1")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first_cursor_page_body: Value = test::read_body_json(resp).await;
    assert_eq!(first_cursor_page_body["data"]["total"], 2);
    assert_eq!(first_cursor_page_body["data"]["limit"], 1);
    assert!(first_cursor_page_body["data"].get("offset").is_none());
    let first_cursor_page_tags = first_cursor_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(first_cursor_page_tags.len(), 1);
    assert_eq!(first_cursor_page_tags[0]["id"], event_id);
    let next_cursor = &first_cursor_page_body["data"]["next_cursor"];
    assert_eq!(next_cursor["sort_order"], 10);
    assert_eq!(next_cursor["name"], "Event");
    assert_eq!(next_cursor["id"], event_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/wardrobe/tags?limit=1&after_sort_order={}&after_name={}&after_id={}",
            next_cursor["sort_order"].as_i64().unwrap(),
            next_cursor["name"].as_str().unwrap(),
            next_cursor["id"].as_i64().unwrap()
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let paged_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(paged_tags_body["data"]["total"], 2);
    assert_eq!(paged_tags_body["data"]["limit"], 1);
    let paged_tags = paged_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(paged_tags.len(), 1);
    assert_eq!(paged_tags[0]["id"], classic_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/wardrobe/tags?limit=30&after_sort_order=20&after_name=Classic&after_id={classic_id}"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let empty_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(empty_tags_body["data"]["total"], 2);
    assert_eq!(empty_tags_body["data"]["limit"], 30);
    assert!(empty_tags_body["data"].get("offset").is_none());
    assert_eq!(
        empty_tags_body["data"]["items"].as_array().unwrap().len(),
        0
    );

    let long_keyword = "a".repeat(97);
    let req = crate::common::request::get()
        .uri(&format!("/api/v1/wardrobe/tags?keyword={long_keyword}"))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(invalid_tags_body["code"], "bad_request");

    let skin = png_texture_with_color(64, 64, image::Rgba([72, 80, 180, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("  Blue Jacket  "), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&user_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(upload_body["data"]["display_name"], "Blue Jacket");
    assert_eq!(upload_body["data"]["name"], "Blue Jacket");
    assert_eq!(upload_body["data"]["library_status"], "private");
    assert_eq!(upload_body["data"]["tags"].as_array().unwrap().len(), 0);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "display_name": "  Renamed Skin  ",
            "visibility": "public"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let update_body: Value = test::read_body_json(resp).await;
    assert_eq!(update_body["data"]["display_name"], "Renamed Skin");
    assert_eq!(update_body["data"]["name"], "Renamed Skin");
    assert_eq!(update_body["data"]["texture_model"], "default");
    assert_eq!(update_body["data"]["visibility"], "public");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let model_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(model_update_body["data"]["display_name"], "Renamed Skin");
    assert_eq!(model_update_body["data"]["texture_model"], "slim");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "display_name": "  Renamed Again  "
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let name_only_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        name_only_update_body["data"]["display_name"],
        "Renamed Again"
    );
    assert_eq!(name_only_update_body["data"]["texture_model"], "slim");
    assert_eq!(name_only_update_body["data"]["visibility"], "public");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "default"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let default_model_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        default_model_update_body["data"]["display_name"],
        "Renamed Again"
    );
    assert_eq!(
        default_model_update_body["data"]["texture_model"],
        "default"
    );
    assert_eq!(default_model_update_body["data"]["visibility"], "public");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [classic_id, event_id, event_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tagged_body: Value = test::read_body_json(resp).await;
    let bound_tags = tagged_body["data"]["tags"].as_array().unwrap();
    assert_eq!(bound_tags.len(), 2);
    assert_eq!(bound_tags[0]["id"], event_id);
    assert_eq!(bound_tags[1]["id"], classic_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/wardrobe/textures?keyword=Renamed&tag_ids={event_id},{classic_id}&tag_search_method=all"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["total"], 1);
    assert_eq!(list_body["data"]["items"][0]["id"], texture_id);
    assert_eq!(
        list_body["data"]["items"][0]["display_name"],
        "Renamed Again"
    );
    assert_eq!(list_body["data"]["items"][0]["texture_model"], "default");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/wardrobe/textures?keyword=Renamed&tag_ids={event_id},999999&tag_search_method=all"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let all_miss_body: Value = test::read_body_json(resp).await;
    assert_eq!(all_miss_body["data"]["total"], 0);
    assert_eq!(
        list_body["data"]["items"][0]["tags"][0]["id"], event_id,
        "wardrobe list should include bound tag metadata"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/wardrobe/textures?keyword=Renamed&tag_ids={event_id},999999&tag_search_method=any"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let any_body: Value = test::read_body_json(resp).await;
    assert_eq!(any_body["data"]["total"], 1);
    assert_eq!(any_body["data"]["items"][0]["id"], texture_id);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let empty_update_body: Value = test::read_body_json(resp).await;
    assert_eq!(empty_update_body["data"]["display_name"], "Renamed Again");
    assert_eq!(empty_update_body["data"]["texture_model"], "default");
    assert_eq!(empty_update_body["data"]["visibility"], "public");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "display_name": null }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let cleared_body: Value = test::read_body_json(resp).await;
    assert_eq!(cleared_body["data"]["display_name"], Value::Null);
    assert_eq!(cleared_body["data"]["name"], texture_hash[..16]);
    assert_eq!(cleared_body["data"]["texture_model"], "default");
    assert_eq!(cleared_body["data"]["visibility"], "public");
}

#[actix_web::test]
async fn wardrobe_texture_tag_boundaries_reject_invalid_duplicate_and_cross_user_inputs() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "tagowner",
        "wardrobe-tag-owner@example.com",
        "password1234"
    );
    let other_access = register_user!(
        app,
        "tagother",
        "wardrobe-tag-other@example.com",
        "password1234"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Featured",
            "color": "#224466"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tag_body: Value = test::read_body_json(resp).await;
    let tag_id = tag_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": " featured ",
            "color": "#112233"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["code"], "texture_library.tag_name_taken");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Broken Color",
            "color": "redred"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let color_body: Value = test::read_body_json(resp).await;
    assert_eq!(color_body["code"], "texture_library.tag_color_invalid");

    let skin = png_texture_with_color(64, 64, image::Rgba([11, 90, 140, 255]));
    let resp = upload_wardrobe_texture_req!(app, &user_access, "skin", Some("default"), &skin);
    assert_eq!(resp.status(), 200);
    let texture_body: Value = test::read_body_json(resp).await;
    let texture_id = texture_body["data"]["id"].as_i64().unwrap();

    let other_skin = png_texture_with_color(64, 64, image::Rgba([22, 91, 141, 255]));
    let resp =
        upload_wardrobe_texture_req!(app, &other_access, "skin", Some("default"), &other_skin);
    assert_eq!(resp.status(), 200);
    let other_texture_body: Value = test::read_body_json(resp).await;
    let other_texture_id = other_texture_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{other_texture_id}/tags"
        ))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let cross_user_body: Value = test::read_body_json(resp).await;
    assert_eq!(cross_user_body["code"], "wardrobe.texture_not_found");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{other_texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let cross_user_patch_body: Value = test::read_body_json(resp).await;
    assert_eq!(cross_user_patch_body["code"], "wardrobe.texture_not_found");

    for missing_texture_id in [0, 9_999_999] {
        let req = crate::common::request::patch()
            .uri(&format!("/api/v1/wardrobe/textures/{missing_texture_id}"))
            .insert_header(common::bearer_header(&user_access))
            .set_json(serde_json::json!({
                "texture_model": "slim"
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 404);
        let missing_texture_body: Value = test::read_body_json(resp).await;
        assert_eq!(missing_texture_body["code"], "wardrobe.texture_not_found");
    }

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "wide"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({
            "texture_model": "slim"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let valid_model_body: Value = test::read_body_json(resp).await;
    assert_eq!(valid_model_body["data"]["texture_model"], "slim");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id, 999999] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_tag_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_tag_body["code"], "texture_library.tag_not_found");

    let too_many_tag_ids = (1..=17).collect::<Vec<_>>();
    let req = crate::common::request::put()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": too_many_tag_ids }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let too_many_body: Value = test::read_body_json(resp).await;
    assert_eq!(too_many_body["code"], "bad_request");

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures?tag_ids=-1")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "display_name": "x".repeat(97) }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let long_name_body: Value = test::read_body_json(resp).await;
    assert_eq!(long_name_body["code"], "wardrobe.texture_name_invalid");

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/texture-library/tags/{tag_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        list_body["data"]["items"][0]["tags"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[actix_web::test]
async fn wardrobe_texture_admin_tag_crud_handles_update_pagination_and_missing_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let user_access = register_user!(
        app,
        "tagcruduser",
        "wardrobe-tag-crud-user@example.com",
        "password1234"
    );

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Alpha",
            "color": "#112233",
            "sort_order": 20
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let alpha_body: Value = test::read_body_json(resp).await;
    let alpha_id = alpha_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Beta",
            "color": "#445566",
            "sort_order": 10
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let beta_body: Value = test::read_body_json(resp).await;
    let beta_id = beta_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{alpha_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "name": "User Rename" }))
        .to_request();
    assert_service_status!(app, req, 403);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "  Gamma  ",
            "color": "#DDEEFF",
            "sort_order": 5
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated_body: Value = test::read_body_json(resp).await;
    assert_eq!(updated_body["data"]["name"], "Gamma");
    assert_eq!(updated_body["data"]["color"], "#ddeeff");
    assert_eq!(updated_body["data"]["sort_order"], 5);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/texture-library/tags?limit=1")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first_page_body: Value = test::read_body_json(resp).await;
    assert_eq!(first_page_body["data"]["total"], 2);
    assert_eq!(first_page_body["data"]["limit"], 1);
    assert!(first_page_body["data"].get("offset").is_none());
    assert_eq!(first_page_body["data"]["items"][0]["id"], alpha_id);
    assert_eq!(first_page_body["data"]["items"][0]["name"], "Gamma");
    let next_cursor = &first_page_body["data"]["next_cursor"];
    assert_eq!(next_cursor["sort_order"], 5);
    assert_eq!(next_cursor["name"], "Gamma");
    assert_eq!(next_cursor["id"], alpha_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/tags?limit=1&after_sort_order={}&after_name={}&after_id={}",
            next_cursor["sort_order"].as_i64().unwrap(),
            next_cursor["name"].as_str().unwrap(),
            next_cursor["id"].as_i64().unwrap()
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let second_page_body: Value = test::read_body_json(resp).await;
    assert_eq!(second_page_body["data"]["items"][0]["id"], beta_id);
    assert_eq!(second_page_body["data"]["items"][0]["name"], "Beta");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{beta_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": " gamma " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["code"], "texture_library.tag_name_taken");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/admin/texture-library/tags/{beta_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let blank_body: Value = test::read_body_json(resp).await;
    assert_eq!(blank_body["code"], "texture_library.tag_name_invalid");

    let req = crate::common::request::patch()
        .uri("/api/v1/admin/texture-library/tags/999999")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "name": "Missing" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_body["code"], "texture_library.tag_not_found");

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/texture-library/tags/999999")
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_delete_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_delete_body["code"], "texture_library.tag_not_found");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/texture-library/tags/{alpha_id}"))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/tags")
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let user_tags_body: Value = test::read_body_json(resp).await;
    let user_tags = user_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(user_tags.len(), 1);
    assert_eq!(user_tags[0]["id"], beta_id);
    assert_eq!(user_tags[0]["name"], "Beta");
}

#[actix_web::test]
async fn wardrobe_texture_upload_name_falls_back_when_missing_or_blank() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let unnamed_skin = png_texture_with_color(64, 64, image::Rgba([121, 33, 44, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &unnamed_skin);
    assert_eq!(resp.status(), 200);
    let unnamed_body: Value = test::read_body_json(resp).await;
    let unnamed_hash = unnamed_body["data"]["hash"].as_str().unwrap();
    assert_eq!(unnamed_body["data"]["display_name"], Value::Null);
    assert_eq!(unnamed_body["data"]["name"], &unnamed_hash[..16]);

    let blank_named_skin = png_texture_with_color(64, 64, image::Rgba([122, 34, 45, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("   "), &blank_named_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let blank_body: Value = test::read_body_json(resp).await;
    let blank_hash = blank_body["data"]["hash"].as_str().unwrap();
    assert_eq!(blank_body["data"]["display_name"], Value::Null);
    assert_eq!(blank_body["data"]["name"], &blank_hash[..16]);
}

#[actix_web::test]
async fn minecraft_texture_metadata_apis_list_current_user_and_admin_views() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "MetaSkin");

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/profiles/minecraft/{profile_id}/textures"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let default_body: Value = test::read_body_json(resp).await;
    let default_items = default_body["data"]
        .as_array()
        .expect("default texture metadata should be an array");
    assert_eq!(default_items.len(), 1);
    assert_eq!(default_items[0]["id"], 0);
    assert_eq!(default_items[0]["texture_id"], 0);
    assert_eq!(default_items[0]["name"], "Default skin");
    assert_eq!(default_items[0]["display_name"], Value::Null);
    assert_eq!(default_items[0]["source"], "default");
    assert_eq!(default_items[0]["texture_type"], "skin");

    let (content_type, body) = texture_multipart_body_with_name(
        Some("slim"),
        Some("  Metadata Skin  "),
        &png_texture(64, 64),
    );
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let wardrobe_texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": wardrobe_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let bind_body: Value = test::read_body_json(resp).await;
    let binding_id = bind_body["data"]["id"].as_i64().unwrap();
    assert!(binding_id > 0);
    assert_eq!(bind_body["data"]["texture_id"], wardrobe_texture_id);
    assert_eq!(bind_body["data"]["name"], "Metadata Skin");
    assert_eq!(bind_body["data"]["display_name"], "Metadata Skin");

    let textures = profile_textures!(app, &profile_id);
    assert_eq!(texture_hash_from_property(&textures, "SKIN"), texture_hash);

    for uri in [
        format!("/api/v1/profiles/minecraft/{profile_id}/textures"),
        format!("/api/v1/admin/minecraft-profiles/{profile_id}/textures"),
    ] {
        let req = crate::common::request::get()
            .uri(&uri)
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        let items = body["data"]
            .as_array()
            .expect("textures should be an array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], binding_id);
        assert_eq!(items[0]["texture_id"], wardrobe_texture_id);
        assert_eq!(items[0]["name"], "Metadata Skin");
        assert_eq!(items[0]["display_name"], "Metadata Skin");
        assert_eq!(items[0]["profile_uuid"], profile_id);
        assert_eq!(items[0]["profile_name"], "MetaSkin");
        assert_eq!(items[0]["hash"], texture_hash);
        assert_eq!(items[0]["texture_type"], "skin");
        assert_eq!(items[0]["texture_model"], "slim");
        assert_eq!(items[0]["width"], 64);
        assert_eq!(items[0]["height"], 64);
        assert_eq!(items[0]["mime_type"], "image/png");
        assert!(items[0]["file_size"].as_i64().unwrap() > 0);
        assert_eq!(
            items[0]["url"].as_str().unwrap(),
            format!("http://localhost/api/yggdrasil/textures/{texture_hash}")
        );
        assert!(items[0]["created_at"].as_str().is_some());
        assert!(items[0]["updated_at"].as_str().is_some());
    }

    let resp =
        upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &png_texture(64, 64));
    assert_eq!(resp.status(), 200);
    let unnamed_body: Value = test::read_body_json(resp).await;
    let unnamed_texture_id = unnamed_body["data"]["id"].as_i64().unwrap();
    let unnamed_hash = unnamed_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(unnamed_body["data"]["display_name"], Value::Null);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": unnamed_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let unnamed_bind_body: Value = test::read_body_json(resp).await;
    assert_eq!(unnamed_bind_body["data"]["id"], binding_id);
    assert_eq!(unnamed_bind_body["data"]["texture_id"], unnamed_texture_id);
    assert_eq!(unnamed_bind_body["data"]["display_name"], Value::Null);
    assert_eq!(unnamed_bind_body["data"]["name"], unnamed_hash[..16]);

    let req = crate::common::request::get()
        .uri("/api/v1/profiles/minecraft/not-a-uuid/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles/not-a-uuid/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn admin_minecraft_profiles_can_be_listed_filtered_and_deleted() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let alpha = create_profile!(app, &access, "AdminAlpha");
    let beta = create_profile!(app, &access, "AdminBeta");
    let login = ygg_login_selected!(app, "admin-profile-delete", beta.as_str(), "AdminBeta");

    let req = crate::common::request::get()
        .uri("/api/v1/auth/me")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let user_id = body["data"]["id"].as_i64().unwrap();

    for uri in [
        "/api/v1/admin/minecraft-profiles?query=alpha".to_string(),
        "/api/v1/admin/minecraft-profiles?name=AdminAlpha".to_string(),
        format!("/api/v1/admin/minecraft-profiles?uuid={alpha}"),
        format!("/api/v1/admin/minecraft-profiles?user_id={user_id}&limit=1"),
    ] {
        let req = crate::common::request::get()
            .uri(&uri)
            .insert_header(common::bearer_header(&access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        assert!(body["data"]["total"].as_u64().unwrap() >= 1);
        assert!(body["data"]["limit"].as_u64().unwrap() >= 1);
        assert!(
            body["data"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["uuid"] == alpha
                    && item["name"] == "AdminAlpha"
                    && item["user_id"] == user_id
                    && item["uploadable_textures"] == "skin,cape")
        );
    }

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles?limit=1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let first_page_body: Value = test::read_body_json(resp).await;
    let first_page_items = first_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(first_page_items.len(), 1);
    let first_profile_id = first_page_items[0]["id"].as_i64().unwrap();
    let cursor = &first_page_body["data"]["next_cursor"];
    assert!(
        cursor.is_object(),
        "profile cursor page should expose next_cursor"
    );
    let cursor_id = cursor["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles?limit=1&after_id={cursor_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let second_page_body: Value = test::read_body_json(resp).await;
    let second_page_items = second_page_body["data"]["items"].as_array().unwrap();
    assert_eq!(second_page_items.len(), 1);
    assert!(
        second_page_items[0]["id"].as_i64().unwrap() > first_profile_id,
        "after_id cursor should advance the profile page"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles?uuid=bad-uuid")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{beta}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/minecraft-profiles?uuid={beta}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["total"], 0);

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "admin-profile-delete"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let delete_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileDelete).await;
    assert_eq!(delete_entry.entity_name.as_deref(), Some("AdminBeta"));
    let details: Value = serde_json::from_str(delete_entry.details.as_ref().unwrap())
        .expect("profile delete audit details should be json");
    assert_eq!(details["profile_uuid"], beta);
    assert_eq!(details["profile_name"], "AdminBeta");
    assert_eq!(details["deleted_texture_count"], 0);
    assert_eq!(details["revoked_token_count"], 1);
}

#[actix_web::test]
async fn admin_can_view_single_minecraft_profile_details() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "DetailUser");

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["uuid"], profile_id);
    assert_eq!(body["data"]["name"], "DetailUser");
    assert_eq!(body["data"]["uploadable_textures"], "skin,cape");
    assert_eq!(body["data"]["texture_model"], "default");

    let req = crate::common::request::get()
        .uri("/api/v1/admin/minecraft-profiles/not-a-uuid")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.uuid_invalid");

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/admin/minecraft-profiles/{profile_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.not_found");
}

#[actix_web::test]
async fn admin_can_rename_any_minecraft_profile_and_duplicate_names_are_rejected() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "AdminRenameA");
    let second_profile = create_profile!(app, &access, "AdminRenameB");
    let login = ygg_login_selected!(
        app,
        "admin-rename-client",
        first_profile.as_str(),
        "AdminRenameA"
    );

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AdminRenamed" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["uuid"], first_profile);
    assert_eq!(body["data"]["name"], "AdminRenamed");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let rename_entry = audit_entry(&state, audit::AuditAction::MinecraftProfileRename).await;
    assert_eq!(rename_entry.entity_name.as_deref(), Some("AdminRenamed"));

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/validate")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "clientToken": "admin-rename-client"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ygg_error(resp, 403, "ForbiddenOperationException", "Invalid token").await;

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AdminRenameB" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_profile.name_taken");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{second_profile}/name"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "name": "AdminRenameB" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["uuid"], second_profile);
    assert_eq!(body["data"]["name"], "AdminRenameB");
}

#[actix_web::test]
async fn admin_texture_deletes_by_profile_type_and_hash_with_audit_and_blob_cleanup() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let first_profile = create_profile!(app, &access, "AdminTexOne");
    let second_profile = create_profile!(app, &access, "AdminTexTwo");
    let first_login = ygg_login_selected!(
        app,
        "admin-texture-one",
        first_profile.as_str(),
        "AdminTexOne"
    );
    let second_login = ygg_login_selected!(
        app,
        "admin-texture-two",
        second_profile.as_str(),
        "AdminTexTwo"
    );

    let skin = png_texture_with_color(64, 64, image::Rgba([7, 8, 9, 255]));
    let resp = upload_texture_req!(
        app,
        &first_login.access_token,
        &first_profile,
        "skin",
        None,
        &skin
    );
    assert_eq!(resp.status(), 204);
    let resp = upload_texture_req!(
        app,
        &second_login.access_token,
        &second_profile,
        "skin",
        None,
        &skin
    );
    assert_eq!(resp.status(), 204);
    let shared_hash =
        texture_hash_from_property(&profile_textures!(app, &first_profile), "SKIN").to_string();

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let items = body["data"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_default_skin_metadata(
        &items[0],
        &first_profile,
        "AdminTexOne",
        expected_default_skin_hash(&first_profile),
    );

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{first_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/admin/minecraft-textures/{shared_hash}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let remaining_count = minecraft_texture::Entity::find()
        .filter(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .and_where(texture_blob::Column::Hash.eq(&shared_hash))
                    .to_owned(),
            ),
        )
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(remaining_count, 0);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{shared_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/minecraft-profiles/00000000000000000000000000000000/textures/skin")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let delete_count = common::audit_entries(&state, audit::AuditAction::MinecraftTextureDelete)
        .await
        .len();
    assert_eq!(delete_count, 2);
}

#[actix_web::test]
async fn yggdrasil_actions_write_audit_entries_with_presentation() {
    let state = common::setup_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let req = crate::common::request::post()
        .uri("/api/v1/profiles/minecraft")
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
    let details: Value = serde_json::from_str(entry.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["identifier"], "SignoutProfile");
}

#[actix_web::test]
async fn yggdrasil_authenticate_rate_limit_uses_protocol_error_body() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let first_resp = ygg_authenticate_attempt(&app, "limited@example.com").await;
    assert_yggdrasil_error(first_resp, 403, "ForbiddenOperationException").await;

    let different_user_resp = ygg_authenticate_attempt(&app, "other@example.com").await;
    assert_yggdrasil_error(different_user_resp, 403, "ForbiddenOperationException").await;

    let limited_resp = ygg_authenticate_attempt(&app, " LIMITED@example.com ").await;
    assert_yggdrasil_rate_limited(limited_resp).await;
}

#[actix_web::test]
async fn yggdrasil_signout_rate_limit_uses_protocol_error_body() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let first_resp = ygg_signout_attempt(&app, "limited@example.com").await;
    assert_yggdrasil_error(first_resp, 403, "ForbiddenOperationException").await;

    let different_user_resp = ygg_signout_attempt(&app, "other@example.com").await;
    assert_yggdrasil_error(different_user_resp, 403, "ForbiddenOperationException").await;

    let limited_resp = ygg_signout_attempt(&app, " LIMITED@example.com ").await;
    assert_yggdrasil_rate_limited(limited_resp).await;
}

#[actix_web::test]
async fn yggdrasil_authenticate_and_signout_take_from_one_identifier_bucket() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let authenticate_first = ygg_authenticate_attempt(&app, "shared@example.com").await;
    assert_yggdrasil_error(authenticate_first, 403, "ForbiddenOperationException").await;

    let signout_limited = ygg_signout_attempt(&app, "shared@example.com").await;
    assert_yggdrasil_rate_limited(signout_limited).await;

    let other_identifier = ygg_signout_attempt(&app, "other@example.com").await;
    assert_yggdrasil_error(other_identifier, 403, "ForbiddenOperationException").await;
}

#[actix_web::test]
async fn yggdrasil_rate_limit_can_be_disabled_without_changing_protocol_errors() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    let first = ygg_authenticate_attempt(&app, "disabled@example.com").await;
    assert_yggdrasil_error(first, 403, "ForbiddenOperationException").await;

    let second = ygg_authenticate_attempt(&app, "disabled@example.com").await;
    assert_yggdrasil_error(second, 403, "ForbiddenOperationException").await;
}

#[actix_web::test]
async fn yggdrasil_authenticate_refused_before_the_password_takes_no_attempt() {
    let state = setup_yggdrasil_with_strict_auth_rate_limit().await;
    let app = create_test_app!(state);

    let invalid_agent = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr(fresh_peer())
        .set_json(serde_json::json!({
            "username": "edge@example.com",
            "password": "wrong-password",
            "agent": { "name": "Minecraft", "version": 2 }
        }))
        .to_request();
    let invalid_agent_resp = test::call_service(&app, invalid_agent).await;
    assert_yggdrasil_error(invalid_agent_resp, 400, "IllegalArgumentException").await;

    let checked = ygg_authenticate_attempt(&app, "edge@example.com").await;
    assert_yggdrasil_error(checked, 403, "ForbiddenOperationException").await;
}

async fn ygg_authenticate_attempt<S, B>(
    app: &S,
    username: &str,
) -> actix_web::dev::ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody + 'static,
{
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/authenticate")
        .peer_addr(fresh_peer())
        .set_json(serde_json::json!({
            "username": username,
            "password": "wrong-password",
            "agent": { "name": "Minecraft", "version": 1 }
        }))
        .to_request();
    test::call_service(app, req).await
}

async fn ygg_signout_attempt<S, B>(app: &S, username: &str) -> actix_web::dev::ServiceResponse<B>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody + 'static,
{
    let req = crate::common::request::post()
        .uri("/api/yggdrasil/authserver/signout")
        .peer_addr(fresh_peer())
        .set_json(serde_json::json!({
            "username": username,
            "password": "wrong-password"
        }))
        .to_request();
    test::call_service(app, req).await
}

async fn assert_yggdrasil_error<B>(
    resp: actix_web::dev::ServiceResponse<B>,
    status: u16,
    error_name: &str,
) where
    B: actix_web::body::MessageBody + 'static,
{
    assert_eq!(resp.status(), status);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], error_name);
    assert!(body["errorMessage"].is_string());
    assert!(body.get("code").is_none());
    assert!(body.get("msg").is_none());
    assert!(body.get("data").is_none());
}

async fn assert_yggdrasil_rate_limited<B>(resp: actix_web::dev::ServiceResponse<B>)
where
    B: actix_web::body::MessageBody + 'static,
{
    assert_eq!(resp.status(), 429);
    let retry_after = resp
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .expect("Retry-After should be a numeric number of seconds");
    assert!(retry_after > 0);

    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], "TooManyRequestsException");
    assert!(
        body["errorMessage"]
            .as_str()
            .unwrap()
            .contains("Too many requests")
    );
    assert!(body.get("code").is_none());
    assert!(body.get("msg").is_none());
    assert!(body.get("data").is_none());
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

#[actix_web::test]
async fn yggdrasil_has_joined_forwards_to_ordered_upstreams_after_local_cache_miss() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let profile_id = "11111111111111111111111111111111";
    let (miss_upstream, miss_handle) = start_mock_session_forward_server(204, None).await;
    let (hit_upstream, hit_handle) = start_mock_session_forward_server(200, None).await;
    let remote_textures_value = base64::engine::general_purpose::STANDARD.encode(
        serde_json::to_vec(&serde_json::json!({
            "timestamp": 1,
            "profileId": profile_id,
            "profileName": "RemoteUser",
            "textures": {
                "SKIN": {
                    "url": format!("{}/textures/remote-skin", hit_upstream.base_url.trim_end_matches("/api/yggdrasil"))
                }
            }
        }))
        .expect("remote textures json should serialize"),
    );
    *hit_upstream
        .profile
        .lock()
        .expect("profile lock should not be poisoned") = Some(serde_json::json!({
        "id": profile_id,
        "name": "RemoteUser",
        "properties": [
            {
                "name": "textures",
                "value": remote_textures_value,
                "signature": "remote-signature"
            }
        ]
    }));

    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let miss = yggdrasil_session_forward_server::ActiveModel {
        display_name: Set("miss upstream".to_string()),
        provider_kind: Set(YggdrasilSessionForwardProviderKind::Remote),
        base_url: Set(Some(miss_upstream.base_url.clone())),
        enabled: Set(true),
        priority: Set(10),
        weight: Set(1),
        timeout_ms: Set(1500),
        texture_forward_enabled: Set(false),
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
    .expect("miss upstream should insert");
    let hit = yggdrasil_session_forward_server::ActiveModel {
        display_name: Set("hit upstream".to_string()),
        provider_kind: Set(YggdrasilSessionForwardProviderKind::Remote),
        base_url: Set(Some(hit_upstream.base_url.clone())),
        enabled: Set(true),
        priority: Set(20),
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
    .expect("hit upstream should insert");

    let app = create_test_app!(state.clone());
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=RemoteUser&serverId=remote-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], profile_id);
    assert_eq!(body["name"], "RemoteUser");
    let req = crate::common::request::get()
        .uri("/api/yggdrasil/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let metadata: Value = test::read_body_json(resp).await;
    let public_key_pem = metadata["signaturePublickey"]
        .as_str()
        .expect("metadata public key should be a string");
    let textures_property = body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let rewritten_value = textures_property["value"]
        .as_str()
        .expect("rewritten textures property should have value");
    let rewritten_signature = textures_property["signature"]
        .as_str()
        .expect("rewritten textures property should be signed");
    verify_property_signature(public_key_pem, rewritten_value, rewritten_signature);
    let rewritten_textures = decode_textures_property(&body);
    let forwarded_url = rewritten_textures["textures"]["SKIN"]["url"]
        .as_str()
        .expect("rewritten texture url should exist");
    assert!(
        forwarded_url.starts_with(
            "http://localhost/api/yggdrasil/sessionserver/session/minecraft/forwardedTextures/"
        ),
        "forwarded texture URL should use this Yggdrasil API root"
    );
    let forwarded_path = forwarded_url
        .strip_prefix("http://localhost")
        .expect("forwarded URL should use configured test origin");
    let forwarded_path_parts = forwarded_path.split('/').collect::<Vec<_>>();
    assert_eq!(forwarded_path_parts[7], hit.id.to_string());
    assert_eq!(forwarded_path_parts[8].len(), 64);
    assert!(
        forwarded_path_parts[8]
            .chars()
            .all(|ch| ch.is_ascii_hexdigit()),
        "forwarded texture hash should be hex"
    );
    assert!(
        !forwarded_url.contains("/textures/remote-skin"),
        "upstream texture URL should not be exposed when texture forwarding is enabled"
    );

    let miss = yggdrasil_session_forward_server::Entity::find_by_id(miss.id)
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("miss upstream row should exist");
    assert!(miss.last_checked_at.is_some());
    assert!(miss.last_success_at.is_some());
    assert!(miss.last_failure_at.is_none());

    let hit = yggdrasil_session_forward_server::Entity::find_by_id(hit.id)
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("hit upstream row should exist");
    assert!(hit.last_checked_at.is_some());
    assert!(hit.last_success_at.is_some());
    assert!(hit.last_failure_at.is_none());

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let miss_audit = audit_entry_by_entity_name(
        &state,
        audit::AuditAction::YggdrasilSessionForwardCheck,
        "miss upstream",
    )
    .await;
    assert_eq!(miss_audit.user_id, 0);
    assert_eq!(
        miss_audit.entity_type,
        audit::AuditEntityType::YggdrasilSession
    );
    let details: Value = serde_json::from_str(miss_audit.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["username"], "RemoteUser");
    assert_eq!(details["upstream_id"], miss.id);
    assert_eq!(details["upstream_name"], "miss upstream");
    assert_eq!(details["provider_kind"], "remote");
    assert_eq!(details["result"], "no_match");
    assert!(details["server_id_hash"].as_str().unwrap().len() >= 32);

    let hit_audit = audit_entry_by_entity_name(
        &state,
        audit::AuditAction::YggdrasilSessionForwardCheck,
        "hit upstream",
    )
    .await;
    let details: Value = serde_json::from_str(hit_audit.details.as_deref().unwrap()).unwrap();
    assert_eq!(details["result"], "matched");
    assert_eq!(details["profile_uuid"], profile_id);
    assert_eq!(details["texture_forward_enabled"], true);

    for upstream in [&miss_upstream, &hit_upstream] {
        let user_agents = upstream
            .user_agents
            .lock()
            .expect("user agents lock should not be poisoned");
        assert!(
            user_agents
                .iter()
                .any(|value| value.starts_with("AsterYggdrasil/")
                    && value.ends_with(" yggdrasil-session-forward")),
            "session forward requests should include AsterYggdrasil User-Agent"
        );
    }

    let req = crate::common::request::get()
        .uri(forwarded_path)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );
    let bytes = test::read_body(resp).await;
    assert!(!bytes.is_empty());

    miss_handle.stop(true).await;
    hit_handle.stop(true).await;
}

#[actix_web::test]
async fn yggdrasil_has_joined_allows_remote_priority_before_local_ay() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let local_profile_id = create_profile!(app, &access, "RankUser");
    let login = ygg_login!(app, "admin@example.com", "rank-local-client");
    let remote_profile_id = "22222222222222222222222222222222";
    let (remote_upstream, remote_handle) = start_mock_session_forward_server(
        200,
        Some(serde_json::json!({
            "id": remote_profile_id,
            "name": "RankUser"
        })),
    )
    .await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": local_profile_id,
            "serverId": "rank-server"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let remote = yggdrasil_session_forward_server::ActiveModel {
        display_name: Set("remote before AY".to_string()),
        provider_kind: Set(YggdrasilSessionForwardProviderKind::Remote),
        base_url: Set(Some(remote_upstream.base_url.clone())),
        enabled: Set(true),
        priority: Set(10),
        weight: Set(1),
        timeout_ms: Set(1500),
        texture_forward_enabled: Set(false),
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
    .expect("remote upstream should insert");

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=RankUser&serverId=rank-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], remote_profile_id);
    assert_eq!(body["name"], "RankUser");

    let remote = yggdrasil_session_forward_server::Entity::find_by_id(remote.id)
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("remote upstream row should exist");
    assert!(remote.last_success_at.is_some());

    let local = yggdrasil_session_forward_server::Entity::find()
        .filter(
            yggdrasil_session_forward_server::Column::ProviderKind
                .eq(YggdrasilSessionForwardProviderKind::Local),
        )
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("local AY forward row should exist");
    assert!(
        local.last_checked_at.is_none(),
        "local AY should not run after higher-priority remote success"
    );

    remote_handle.stop(true).await;
}

#[actix_web::test]
async fn yggdrasil_has_joined_uses_mojang_session_endpoint_path() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let remote_profile_id = "33333333333333333333333333333333";
    let (remote_upstream, remote_handle) = start_mock_session_forward_server(
        200,
        Some(serde_json::json!({
            "id": remote_profile_id,
            "name": "MojangPathUser"
        })),
    )
    .await;

    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    yggdrasil_session_forward_server::ActiveModel {
        display_name: Set("mojang endpoint mock".to_string()),
        provider_kind: Set(YggdrasilSessionForwardProviderKind::Remote),
        endpoint_kind: Set(
            aster_yggdrasil::types::yggdrasil::YggdrasilSessionForwardEndpointKind::MojangSession,
        ),
        base_url: Set(Some(remote_upstream.root_url.clone())),
        enabled: Set(true),
        priority: Set(10),
        weight: Set(1),
        timeout_ms: Set(1500),
        texture_forward_enabled: Set(false),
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
    .expect("mojang endpoint upstream should insert");

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=MojangPathUser&serverId=mojang-path-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], remote_profile_id);

    let (used_mojang_path, used_authlib_path) = {
        let paths = remote_upstream
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned");
        (
            paths
                .iter()
                .any(|path| path == "/session/minecraft/hasJoined"),
            paths
                .iter()
                .any(|path| path == "/sessionserver/session/minecraft/hasJoined"),
        )
    };
    assert!(used_mojang_path);
    assert!(!used_authlib_path);

    remote_handle.stop(true).await;
}

#[actix_web::test]
async fn yggdrasil_session_forward_cache_invalidates_after_disable_and_delete() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let remote_profile_id = "44444444444444444444444444444444";
    let (remote_upstream, remote_handle) = start_mock_session_forward_server(
        200,
        Some(serde_json::json!({
            "id": remote_profile_id,
            "name": "ForwardCacheUser"
        })),
    )
    .await;

    let req = crate::common::request::post()
        .uri("/api/v1/admin/yggdrasil/session-forward-servers")
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({
            "display_name": "Forward Cache Remote",
            "base_url": remote_upstream.base_url.clone(),
            "endpoint_kind": "authlib_injector",
            "enabled": true,
            "priority": 10,
            "weight": 1,
            "timeout_ms": 1500
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: Value = test::read_body_json(resp).await;
    let remote_id = body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ForwardCacheUser&serverId=forward-cache-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], remote_profile_id);
    assert_eq!(
        remote_upstream
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .len(),
        1
    );

    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/admin/yggdrasil/session-forward-servers/{remote_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "enabled": false }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ForwardCacheUser&serverId=forward-cache-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    assert_eq!(
        remote_upstream
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .len(),
        1,
        "disabled forward server must not be reused from cached enabled-server list"
    );

    let req = crate::common::request::patch()
        .uri(&format!(
            "/api/v1/admin/yggdrasil/session-forward-servers/{remote_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "enabled": true }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ForwardCacheUser&serverId=forward-cache-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        remote_upstream
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .len(),
        2
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/yggdrasil/session-forward-servers/{remote_id}"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=ForwardCacheUser&serverId=forward-cache-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    assert_eq!(
        remote_upstream
            .request_paths
            .lock()
            .expect("request paths lock should not be poisoned")
            .len(),
        2,
        "deleted forward server must not be reused from cached enabled-server list"
    );

    remote_handle.stop(true).await;
}

#[actix_web::test]
async fn yggdrasil_has_joined_falls_back_to_local_ay_after_remote_no_match() {
    let state = setup_yggdrasil_with_memory_cache().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let local_profile_id = create_profile!(app, &access, "FallbackUser");
    let login = ygg_login!(app, "admin@example.com", "fallback-local-client");
    let (remote_upstream, remote_handle) = start_mock_session_forward_server(204, None).await;

    let req = crate::common::request::post()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/join")
        .set_json(serde_json::json!({
            "accessToken": login.access_token,
            "selectedProfile": local_profile_id,
            "serverId": "fallback-server"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let now = aster_yggdrasil::runtime::clock::system_clock()
        .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
        .expect("the system clock should read");
    let remote = yggdrasil_session_forward_server::ActiveModel {
        display_name: Set("remote miss before AY".to_string()),
        provider_kind: Set(YggdrasilSessionForwardProviderKind::Remote),
        base_url: Set(Some(remote_upstream.base_url.clone())),
        enabled: Set(true),
        priority: Set(10),
        weight: Set(1),
        timeout_ms: Set(1500),
        texture_forward_enabled: Set(false),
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
    .expect("remote upstream should insert");

    let req = crate::common::request::get()
        .uri("/api/yggdrasil/sessionserver/session/minecraft/hasJoined?username=FallbackUser&serverId=fallback-server")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], local_profile_id);
    assert_eq!(body["name"], "FallbackUser");

    let remote = yggdrasil_session_forward_server::Entity::find_by_id(remote.id)
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("remote upstream row should exist");
    assert!(remote.last_success_at.is_some());

    let local = yggdrasil_session_forward_server::Entity::find()
        .filter(
            yggdrasil_session_forward_server::Column::ProviderKind
                .eq(YggdrasilSessionForwardProviderKind::Local),
        )
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("local AY forward row should exist");
    assert!(local.last_success_at.is_some());

    remote_handle.stop(true).await;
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

async fn audit_entry(
    state: &aster_yggdrasil::runtime::AppState,
    action: audit::AuditAction,
) -> audit::AuditLogEntry {
    // Newest first: the last one is the first recorded.
    common::audit_entries(state, action)
        .await
        .pop()
        .expect("audit entry should exist")
}

async fn audit_entry_by_entity_name(
    state: &aster_yggdrasil::runtime::AppState,
    action: audit::AuditAction,
    entity_name: &str,
) -> audit::AuditLogEntry {
    // Newest first, so the first match is the latest entry under that name.
    common::audit_entries(state, action)
        .await
        .into_iter()
        .find(|entry| entry.entity_name.as_deref() == Some(entity_name))
        .expect("audit entry should exist")
}

struct YggLogin {
    access_token: String,
}

async fn assert_ygg_error<B>(
    resp: actix_web::dev::ServiceResponse<B>,
    status: u16,
    error: &str,
    message_contains: &str,
) where
    B: actix_web::body::MessageBody + 'static,
{
    assert_eq!(resp.status().as_u16(), status);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["error"], error);
    assert!(
        body["errorMessage"]
            .as_str()
            .unwrap()
            .contains(message_contains),
        "expected errorMessage to contain {message_contains:?}, got {:?}",
        body["errorMessage"]
    );
}

async fn assert_user_ban_api_error<B>(resp: actix_web::dev::ServiceResponse<B>)
where
    B: actix_web::body::MessageBody + 'static,
{
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "user_ban.forbidden");
    // ban rejections carry no retryability metadata; error object omitted
    assert!(body["error"].is_null());
}

fn assert_unsigned_uuid(value: &str) {
    assert_eq!(value.len(), 32);
    assert!(
        value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "expected unsigned UUID hex string, got {value:?}"
    );
}

fn png_texture(width: u32, height: u32) -> Vec<u8> {
    png_texture_with_color(width, height, image::Rgba([128, 64, 32, 255]))
}

fn png_texture_with_color(width: u32, height: u32, color: image::Rgba<u8>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let image = image::RgbaImage::from_pixel(width, height, color);
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("test png should encode");
    bytes
}

#[actix_web::test]
async fn wardrobe_upload_can_be_bound_and_unbound_from_profile_later() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "WardrobeUser");

    let (content_type, body) = texture_multipart_body_with_name(
        Some("slim"),
        Some("Wardrobe Jacket"),
        &png_texture(64, 64),
    );
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let wardrobe_texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let wardrobe_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();
    assert_eq!(upload_body["data"]["name"], "Wardrobe Jacket");
    assert_eq!(upload_body["data"]["display_name"], "Wardrobe Jacket");
    assert_eq!(upload_body["data"]["texture_type"], "skin");
    assert_eq!(upload_body["data"]["texture_model"], "slim");
    assert_eq!(upload_body["data"]["visibility"], "private");

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(list_body["data"]["items"][0]["id"], wardrobe_texture_id);
    assert_eq!(list_body["data"]["items"][0]["visibility"], "private");

    // Private and not yet bound: the byte route refuses the hash until the
    // wardrobe texture is bound to the profile below.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{wardrobe_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);
    assert_default_skin_textures(&textures, &profile_id, "WardrobeUser");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": wardrobe_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let bind_body: Value = test::read_body_json(resp).await;
    let binding_id = bind_body["data"]["id"].as_i64().unwrap();
    assert!(binding_id > 0);
    assert_eq!(bind_body["data"]["texture_id"], wardrobe_texture_id);
    assert_eq!(bind_body["data"]["name"], "Wardrobe Jacket");
    assert_eq!(bind_body["data"]["display_name"], "Wardrobe Jacket");
    assert_eq!(bind_body["data"]["hash"], wardrobe_hash);
    assert_eq!(bind_body["data"]["profile_uuid"], profile_id);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/minecraft-profiles/{profile_id}/textures"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_textures_body: Value = test::read_body_json(resp).await;
    let admin_items = admin_textures_body["data"].as_array().unwrap();
    assert_eq!(admin_items.len(), 1);
    assert_eq!(admin_items[0]["id"], binding_id);
    assert_eq!(admin_items[0]["texture_id"], wardrobe_texture_id);
    assert_eq!(admin_items[0]["name"], "Wardrobe Jacket");
    assert_eq!(admin_items[0]["display_name"], "Wardrobe Jacket");

    let textures = profile_textures!(app, &profile_id);
    assert_eq!(texture_hash_from_property(&textures, "SKIN"), wardrobe_hash);
    assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let bind_entry = audit_entry(&state, audit::AuditAction::MinecraftTextureBind).await;
    assert_eq!(
        bind_entry.entity_type,
        audit::AuditEntityType::MinecraftTexture
    );
    assert_eq!(bind_entry.entity_name.as_deref(), Some("WardrobeUser"));
    let bind_details: Value = serde_json::from_str(bind_entry.details.as_ref().unwrap())
        .expect("texture bind details should be json");
    assert_eq!(bind_details["profile_uuid"], profile_id);
    assert_eq!(bind_details["profile_name"], "WardrobeUser");
    assert_eq!(bind_details["texture_type"], "skin");
    assert_eq!(bind_details["texture_model"], "slim");
    assert_eq!(bind_details["texture_hash"], wardrobe_hash);
    assert_eq!(bind_details["width"], 64);
    assert_eq!(bind_details["height"], 64);
    assert!(bind_details["file_size"].as_i64().unwrap() > 0);

    let req = crate::common::request::get()
        .uri("/api/v1/admin/audit-logs")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let audit_body: Value = test::read_body_json(resp).await;
    let bind_presentation = audit_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["action"] == "minecraft_texture_bind")
        .and_then(|item| item.get("presentation"))
        .expect("bind audit presentation should exist");
    assert_eq!(
        bind_presentation["summary"]["code"],
        "minecraft_texture_bind"
    );
    assert_eq!(
        bind_presentation["detail"]["code"],
        "minecraft_texture_bound"
    );

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{wardrobe_texture_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    assert_eq!(list_body["data"]["items"].as_array().unwrap().len(), 0);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/yggdrasil/sessionserver/session/minecraft/profile/{profile_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let profile_body: Value = test::read_body_json(resp).await;
    let textures = decode_textures_property(&profile_body);
    assert_default_skin_textures(&textures, &profile_id, "WardrobeUser");

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{wardrobe_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let replacement_skin = png_texture_with_color(64, 64, image::Rgba([22, 33, 44, 255]));
    let resp =
        upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &replacement_skin);
    assert_eq!(resp.status(), 200);
    let replacement_body: Value = test::read_body_json(resp).await;
    let replacement_id = replacement_body["data"]["id"].as_i64().unwrap();
    let replacement_hash = replacement_body["data"]["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": replacement_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let replacement_bind_body: Value = test::read_body_json(resp).await;
    let replacement_binding_id = replacement_bind_body["data"]["id"].as_i64().unwrap();
    assert!(replacement_binding_id > binding_id);
    assert_eq!(replacement_bind_body["data"]["texture_id"], replacement_id);
    assert_eq!(replacement_bind_body["data"]["display_name"], Value::Null);
    assert_eq!(
        replacement_bind_body["data"]["name"],
        replacement_hash[..16],
        "metadata name should fall back to hash prefix when display_name is absent"
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // The unbind released the slot's binding, and with it the hash's last
    // consumption grant: the texture stays collected but is no longer served.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{replacement_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn wardrobe_upload_accepts_public_visibility_and_rejects_unknown_values() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let public_skin = png_texture_with_color(64, 64, image::Rgba([66, 77, 88, 255]));
    let (content_type, body) =
        texture_multipart_body_with_visibility(Some("default"), Some("public"), &public_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let public_texture_id = upload_body["data"]["id"].as_i64().unwrap();
    assert_eq!(upload_body["data"]["visibility"], "public");

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list_body: Value = test::read_body_json(resp).await;
    let listed = list_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == public_texture_id)
        .expect("public wardrobe texture should be listed");
    assert_eq!(listed["visibility"], "public");

    let (content_type, body) = texture_multipart_body_with_visibility(
        Some("default"),
        Some("friends-only"),
        &png_texture(64, 64),
    );
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.invalid_dimensions");
}

#[actix_web::test]
async fn wardrobe_upload_rejects_streams_over_runtime_size_limit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let png = png_texture(64, 64);
    let max_upload_bytes =
        aster_forge_utils::numbers::usize_to_u64(png.len(), "test png size").unwrap() - 1;
    common::store_setting(
        &state,
        YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.key(),
        &max_upload_bytes.to_string(),
    )
    .await;

    let (content_type, body) = texture_multipart_body(None, &png);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.invalid_dimensions");
}

#[actix_web::test]
async fn wardrobe_upload_storage_errors_hide_internal_details() {
    let mut state = setup_yggdrasil().await;
    state.texture_storage = Arc::new(FailingObjectStorage);
    let app = create_test_app!(state);
    let access = setup_admin!(app);

    let resp =
        upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &png_texture(64, 64));
    assert_eq!(resp.status(), 500);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "minecraft_texture.storage_failed");

    let response_text = body.to_string();
    for hidden in [
        "S3",
        "s3.internal",
        "bucket",
        "private",
        "connection refused",
    ] {
        assert!(
            !response_text.contains(hidden),
            "storage response must not expose internal detail {hidden:?}: {response_text}"
        );
    }
}

#[actix_web::test]
async fn public_texture_library_lists_public_textures_and_copies_to_user_wardrobe() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "publisher",
        "texture-publisher@example.com",
        "password1234"
    );
    let consumer_access = register_user!(
        app,
        "consumer",
        "texture-consumer@example.com",
        "password1234"
    );
    let blank_consumer_access = register_user!(
        app,
        "blankconsumer",
        "texture-blank-consumer@example.com",
        "password1234"
    );
    let null_consumer_access = register_user!(
        app,
        "nullconsumer",
        "texture-null-consumer@example.com",
        "password1234"
    );
    let invalid_consumer_access = register_user!(
        app,
        "invalidconsumer",
        "texture-invalid-consumer@example.com",
        "password1234"
    );
    let legacy_consumer_access = register_user!(
        app,
        "legacyconsumer",
        "texture-legacy-consumer@example.com",
        "password1234"
    );
    let fallback_publisher_access = register_user!(
        app,
        "plainpublisher",
        "plain-publisher@example.com",
        "password1234"
    );

    let req = crate::common::request::patch()
        .uri("/api/v1/auth/profile")
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "display_name": "  Texture Artist  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let publisher =
        common::accounts::account_by_identifier(&state, "texture-publisher@example.com")
            .await
            .expect("publisher user should exist");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Featured",
            "color": "#228855",
            "sort_order": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tag_body: Value = test::read_body_json(resp).await;
    let tag_id = tag_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri("/api/v1/texture-library/tags?limit=1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(public_tags_body["data"]["total"], 1);
    assert_eq!(public_tags_body["data"]["limit"], 1);
    assert!(public_tags_body["data"].get("offset").is_none());
    assert!(public_tags_body["data"]["next_cursor"].is_null());
    let public_tags = public_tags_body["data"]["items"].as_array().unwrap();
    assert_eq!(public_tags.len(), 1);
    assert_eq!(public_tags[0]["id"], tag_id);
    assert_eq!(public_tags[0]["name"], "Featured");
    assert!(
        !public_tags_body
            .to_string()
            .contains("texture-publisher@example.com"),
        "public tag list must not expose uploader data"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/texture-library/tags?limit=30&keyword=fea")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let filtered_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(filtered_public_tags_body["data"]["total"], 1);
    assert_eq!(filtered_public_tags_body["data"]["limit"], 30);
    assert!(filtered_public_tags_body["data"].get("offset").is_none());
    let filtered_public_tags = filtered_public_tags_body["data"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(filtered_public_tags.len(), 1);
    assert_eq!(filtered_public_tags[0]["id"], tag_id);

    let req = crate::common::request::get()
        .uri("/api/v1/texture-library/tags?limit=30&keyword=missing")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let missing_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_public_tags_body["data"]["total"], 0);
    assert_eq!(
        missing_public_tags_body["data"]["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/tags?limit=30&after_sort_order=1&after_name=Featured&after_id={tag_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let empty_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(empty_public_tags_body["data"]["total"], 1);
    assert_eq!(empty_public_tags_body["data"]["limit"], 30);
    assert!(empty_public_tags_body["data"].get("offset").is_none());
    assert_eq!(
        empty_public_tags_body["data"]["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let long_keyword = "a".repeat(97);
    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/tags?keyword={long_keyword}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_public_tags_body: Value = test::read_body_json(resp).await;
    assert_eq!(invalid_public_tags_body["code"], "bad_request");

    let public_skin = png_texture_with_color(64, 64, image::Rgba([170, 44, 55, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("slim"), Some("  Public Jacket  "), &public_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&publisher_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_upload_body: Value = test::read_body_json(resp).await;
    let public_texture_id = public_upload_body["data"]["id"].as_i64().unwrap();
    let public_hash = public_upload_body["data"]["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{public_texture_id}"))
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{public_texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let submission_body: Value = test::read_body_json(resp).await;
    assert_eq!(submission_body["data"]["library_status"], "pending_review");
    let public_round_id = submission_body["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{public_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "review_note": "good texture",
            "tag_ids": [tag_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let approved_body: Value = test::read_body_json(resp).await;
    assert_eq!(approved_body["data"]["library_status"], "published");
    assert_eq!(
        approved_body["data"]["uploader"]["avatar"]["url_512"],
        Value::Null
    );

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{public_texture_id}/tags"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let private_skin = png_texture_with_color(64, 64, image::Rgba([171, 45, 56, 255]));
    let resp = upload_wardrobe_texture_req!(
        app,
        &publisher_access,
        "skin",
        Some("default"),
        &private_skin
    );
    assert_eq!(resp.status(), 200);
    let private_body: Value = test::read_body_json(resp).await;
    let private_texture_id = private_body["data"]["id"].as_i64().unwrap();
    let private_hash = private_body["data"]["hash"].as_str().unwrap().to_string();

    let fallback_skin = png_texture_with_color(64, 64, image::Rgba([172, 46, 57, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Fallback Skin"), &fallback_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&fallback_publisher_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let fallback_body: Value = test::read_body_json(resp).await;
    let fallback_texture_id = fallback_body["data"]["id"].as_i64().unwrap();
    let fallback_hash = fallback_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{fallback_texture_id}"))
        .insert_header(common::bearer_header(&fallback_publisher_access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{fallback_texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&fallback_publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let fallback_submission: Value = test::read_body_json(resp).await;
    let fallback_round_id = fallback_submission["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{fallback_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "fallback ok" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?texture_type=skin&keyword=Public&tag_ids={tag_id}&tag_search_method=all"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let library_body: Value = test::read_body_json(resp).await;
    assert_eq!(library_body["data"]["total"], 1);
    let public_items = library_body["data"]["items"].as_array().unwrap();
    assert_eq!(public_items[0]["id"], public_texture_id);
    assert_eq!(public_items[0]["name"], "Public Jacket");
    assert_eq!(public_items[0]["visibility"], "public");
    assert_eq!(public_items[0]["tags"][0]["id"], tag_id);
    assert_eq!(
        public_items[0]["uploader"]["public_uuid"],
        publisher.account().public_id().get().simple().to_string()
    );
    assert_eq!(public_items[0]["uploader"]["id"], publisher.id());
    assert_eq!(public_items[0]["uploader"]["username"], "publisher");
    assert_eq!(public_items[0]["uploader"]["name"], "Texture Artist");
    assert_eq!(public_items[0]["uploader"]["avatar"]["source"], "none");
    assert_eq!(
        public_items[0]["uploader"]["avatar"]["url_512"],
        Value::Null
    );
    assert_eq!(public_items[0]["uploader"]["email"], Value::Null);
    assert!(
        !library_body
            .to_string()
            .contains("texture-publisher@example.com"),
        "public library response must not expose uploader email"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?texture_type=skin&keyword=Public&tag_ids={tag_id},999999&tag_search_method=any"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let any_library_body: Value = test::read_body_json(resp).await;
    assert_eq!(any_library_body["data"]["total"], 1);
    assert_eq!(
        any_library_body["data"]["items"][0]["id"],
        public_texture_id
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?texture_type=skin&keyword=Public&tag_ids={tag_id},999999&tag_search_method=all"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let all_public_miss_body: Value = test::read_body_json(resp).await;
    assert_eq!(all_public_miss_body["data"]["total"], 0);

    let req = crate::common::request::get()
        .uri("/api/v1/texture-library/textures?tag_ids=-1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_tag_ids_body: Value = test::read_body_json(resp).await;
    assert_eq!(invalid_tag_ids_body["code"], "validation.failed");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let detail_body: Value = test::read_body_json(resp).await;
    assert_eq!(detail_body["data"]["id"], public_texture_id);
    assert_eq!(detail_body["data"]["name"], "Public Jacket");
    assert_eq!(detail_body["data"]["visibility"], "public");
    assert_eq!(detail_body["data"]["tags"][0]["id"], tag_id);
    assert_eq!(
        detail_body["data"]["uploader"]["public_uuid"],
        publisher.account().public_id().get().simple().to_string()
    );
    assert_eq!(detail_body["data"]["uploader"]["id"], publisher.id());
    assert_eq!(detail_body["data"]["uploader"]["username"], "publisher");
    assert_eq!(detail_body["data"]["uploader"]["name"], "Texture Artist");
    assert_eq!(detail_body["data"]["uploader"]["avatar"]["source"], "none");
    assert_eq!(
        detail_body["data"]["uploader"]["avatar"]["url_512"],
        Value::Null
    );
    assert!(
        !detail_body
            .to_string()
            .contains("texture-publisher@example.com"),
        "public texture detail must not expose uploader email"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/texture-library/textures?keyword=Fallback")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let fallback_library_body: Value = test::read_body_json(resp).await;
    assert_eq!(fallback_library_body["data"]["total"], 1);
    assert_eq!(
        fallback_library_body["data"]["items"][0]["uploader"]["name"],
        "plainpublisher"
    );
    assert!(
        !fallback_library_body
            .to_string()
            .contains("plain-publisher@example.com"),
        "public library response must not expose fallback uploader email"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?keyword={}",
            &private_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let library_body: Value = test::read_body_json(resp).await;
    assert_eq!(library_body["data"]["total"], 0);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures/{private_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let private_detail_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        private_detail_body["code"],
        "texture_library.texture_not_found"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/texture-library/textures/0")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let invalid_detail_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        invalid_detail_body["code"],
        "texture_library.texture_not_found"
    );

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .to_request();
    assert_service_status!(app, req, 401);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{private_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_body["code"], "texture_library.texture_not_found");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&invalid_consumer_access))
        .insert_header(("Content-Type", "application/json"))
        .set_payload("{")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let malformed_body: Value = test::read_body_json(resp).await;
    assert_eq!(malformed_body["code"], "request.malformed");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&legacy_consumer_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let legacy_copy_body: Value = test::read_body_json(resp).await;
    assert_eq!(legacy_copy_body["data"]["display_name"], "Public Jacket");
    assert_eq!(legacy_copy_body["data"]["name"], "Public Jacket");

    let conflict_skin = png_texture_with_color(64, 64, image::Rgba([173, 47, 58, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Taken Name"), &conflict_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&consumer_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "  Taken Name  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let taken_body: Value = test::read_body_json(resp).await;
    assert_eq!(taken_body["code"], "wardrobe.texture_name_taken");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "  Library Copy  " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let copied_body: Value = test::read_body_json(resp).await;
    let copied_id = copied_body["data"]["id"].as_i64().unwrap();
    assert_ne!(copied_id, public_texture_id);
    assert_eq!(copied_body["data"]["hash"], public_hash);
    assert_eq!(copied_body["data"]["display_name"], "Library Copy");
    assert_eq!(copied_body["data"]["name"], "Library Copy");
    assert_eq!(copied_body["data"]["visibility"], "private");
    assert_eq!(copied_body["data"]["tags"][0]["id"], tag_id);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&consumer_access))
        .set_json(serde_json::json!({ "display_name": "Should Not Rename" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["data"]["id"], copied_id);
    assert_eq!(duplicate_body["data"]["name"], "Library Copy");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&blank_consumer_access))
        .set_json(serde_json::json!({ "display_name": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let blank_copy_body: Value = test::read_body_json(resp).await;
    assert_eq!(blank_copy_body["data"]["display_name"], Value::Null);
    assert_ne!(blank_copy_body["data"]["name"], "Public Jacket");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{fallback_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&null_consumer_access))
        .set_json(serde_json::json!({ "display_name": null }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let null_copy_body: Value = test::read_body_json(resp).await;
    assert_eq!(null_copy_body["data"]["hash"], fallback_hash);
    assert_eq!(null_copy_body["data"]["display_name"], Value::Null);
    assert_ne!(null_copy_body["data"]["name"], "Fallback Skin");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{public_texture_id}/copy"
        ))
        .insert_header(common::bearer_header(&invalid_consumer_access))
        .set_json(serde_json::json!({ "display_name": "x".repeat(97) }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let invalid_name_body: Value = test::read_body_json(resp).await;
    assert_eq!(invalid_name_body["code"], "wardrobe.texture_name_invalid");

    let resp =
        list_wardrobe_textures_req!(app, &consumer_access, "/api/v1/wardrobe/textures?limit=100");
    assert_eq!(resp.status(), 200);
    let wardrobe_body: Value = test::read_body_json(resp).await;
    let copied_items = wardrobe_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["hash"] == public_hash)
        .collect::<Vec<_>>();
    assert_eq!(copied_items.len(), 1);
    assert_eq!(copied_items[0]["id"], copied_id);
}

#[actix_web::test]
async fn texture_library_submission_respects_review_and_enabled_config() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);

    let skin = png_texture_with_color(64, 64, image::Rgba([90, 120, 150, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Review Skin"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let private_body: Value = test::read_body_json(resp).await;
    assert_eq!(private_body["code"], "texture_library.texture_not_public");

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let pending_body: Value = test::read_body_json(resp).await;
    assert_eq!(pending_body["data"]["library_status"], "pending_review");
    let texture_round_id = pending_body["data"]["library_round_id"].as_i64().unwrap();

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/texture-library/textures/{texture_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{texture_round_id}/reject"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "review_note": "needs cleanup" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rejected_body: Value = test::read_body_json(resp).await;
    assert_eq!(rejected_body["data"]["library_status"], "rejected");
    assert_eq!(
        rejected_body["data"]["library_review_note"],
        "needs cleanup"
    );

    common::store_setting(&state, TEXTURE_LIBRARY_REVIEW_REQUIRED.key(), "false").await;

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let published_body: Value = test::read_body_json(resp).await;
    assert_eq!(published_body["data"]["library_status"], "published");

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/texture-library/textures/{texture_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    common::store_setting(&state, TEXTURE_LIBRARY_ENABLED.key(), "false").await;

    let req = crate::common::request::get()
        .uri(&format!("/api/v1/texture-library/textures/{texture_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let disabled_body: Value = test::read_body_json(resp).await;
    assert_eq!(disabled_body["code"], "texture_library.disabled");
}

#[actix_web::test]
async fn texture_library_admin_filters_permissions_and_state_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let texture_operator_access = create_operator_user(
        &app,
        &admin_access,
        "texture-reviewer",
        "texture-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let users_operator_access = create_operator_user(
        &app,
        &admin_access,
        "users-reviewer",
        "users-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;
    let user_access = register_user!(
        app,
        "libraryedgeuser",
        "library-edge-user@example.com",
        "password1234"
    );
    let other_access = register_user!(
        app,
        "libraryother",
        "library-other@example.com",
        "password1234"
    );
    let owner = common::accounts::account_by_identifier(&state, "library-edge-user@example.com")
        .await
        .expect("library owner should exist");
    user::profile::set_avatar_source(&state, &owner, AvatarSource::Gravatar)
        .await
        .expect("owner avatar source should update");

    let req = crate::common::request::post()
        .uri("/api/v1/admin/texture-library/tags")
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({
            "name": "Edge",
            "color": "#2277aa",
            "sort_order": 1
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tag_body: Value = test::read_body_json(resp).await;
    let tag_id = tag_body["data"]["id"].as_i64().unwrap();

    let skin = png_texture_with_color(64, 64, image::Rgba([22, 44, 66, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Edge Review"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&user_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}/tags"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "tag_ids": [tag_id] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&other_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let scope_submission: Value = test::read_body_json(resp).await;
    let scope_round_id = scope_submission["data"]["library_round_id"]
        .as_i64()
        .unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&users_operator_access))
        .set_json(serde_json::json!({ "review_note": "blocked" }))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "auth.admin_required");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/reject"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let blank_reject_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        blank_reject_body["code"],
        "texture_library.review_note_invalid"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/texture-library/textures?library_status=pending_review&visibility=public&published=false")
        .insert_header(common::bearer_header(&texture_operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let pending_list: Value = test::read_body_json(resp).await;
    assert_eq!(pending_list["data"]["total"], 1);
    assert_eq!(pending_list["data"]["items"][0]["id"], texture_id);
    assert_eq!(
        pending_list["data"]["items"][0]["uploader"]["avatar"]["url_512"],
        "https://www.gravatar.com/avatar/3fcb49d34400dab425783471044923f4?d=identicon&s=512&r=g"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures?texture_type=skin&tag_ids={tag_id}&tag_search_method=all&keyword=Edge"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let filtered_list: Value = test::read_body_json(resp).await;
    assert_eq!(filtered_list["data"]["total"], 1);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({
            "review_note": "approved",
            "tag_ids": [tag_id, tag_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let approved_body: Value = test::read_body_json(resp).await;
    assert_eq!(approved_body["data"]["library_status"], "published");
    assert_eq!(approved_body["data"]["library_review_note"], "approved");
    assert_eq!(
        approved_body["data"]["uploader"]["avatar"]["url_512"],
        "https://www.gravatar.com/avatar/3fcb49d34400dab425783471044923f4?d=identicon&s=512&r=g"
    );

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/approve"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "again" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let approve_again_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        approve_again_body["code"],
        "texture_library.texture_not_pending"
    );

    let req = crate::common::request::get()
        .uri("/api/v1/admin/texture-library/textures?published=true&library_status=published")
        .insert_header(common::bearer_header(&texture_operator_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let published_list: Value = test::read_body_json(resp).await;
    assert_eq!(published_list["data"]["total"], 1);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let withdrawn_body: Value = test::read_body_json(resp).await;
    assert_eq!(withdrawn_body["data"]["library_status"], "private");
    assert_eq!(withdrawn_body["data"]["library_review_note"], Value::Null);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{scope_round_id}/unpublish"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "not published" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let unpublish_private_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        unpublish_private_body["code"],
        "texture_library.texture_not_published"
    );

    common::store_setting(&state, TEXTURE_LIBRARY_REVIEW_REQUIRED.key(), "false").await;

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .set_json(serde_json::json!({ "visibility": "private" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let private_body: Value = test::read_body_json(resp).await;
    assert_eq!(private_body["data"]["visibility"], "private");
    assert_eq!(private_body["data"]["library_status"], "private");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let hidden_list: Value = test::read_body_json(resp).await;
    assert_eq!(hidden_list["data"]["total"], 0);
}

#[actix_web::test]
async fn admin_texture_library_delete_removes_texture_profile_bindings_and_audit() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let owner_access = register_user!(app, "libdel", "libdel@example.com", "password1234");
    let profile_uuid = create_profile!(app, &owner_access, "DeleteLibraryTex");

    let skin = png_texture_with_color(64, 64, image::Rgba([99, 33, 77, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Delete Me"), &skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();
    let texture_hash = upload_body["data"]["hash"].as_str().unwrap().to_string();

    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_uuid}/textures/skin"
        ))
        .insert_header(common::bearer_header(&owner_access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let binding_count = minecraft_profile_texture::Entity::find()
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(binding_count, 1);
    assert_eq!(
        texture_hash_from_property(&profile_textures!(app, &profile_uuid), "SKIN"),
        texture_hash
    );

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let duplicate_delete_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        duplicate_delete_body["code"],
        "texture_library.texture_not_found"
    );

    let binding_count = minecraft_profile_texture::Entity::find()
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture_id))
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(
        binding_count, 0,
        "profile binding must be explicitly removed"
    );
    let texture_count = minecraft_texture::Entity::find_by_id(texture_id)
        .count(state.writer_db())
        .await
        .unwrap();
    assert_eq!(texture_count, 0);
    assert_eq!(
        texture_hash_from_property(&profile_textures!(app, &profile_uuid), "SKIN"),
        expected_default_skin_hash(&profile_uuid),
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    let missing_body: Value = test::read_body_json(resp).await;
    assert_eq!(missing_body["code"], "texture_library.texture_not_found");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let admin_list: Value = test::read_body_json(resp).await;
    assert_eq!(admin_list["data"]["total"], 0);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit = common::audit_entries(&state, audit::AuditAction::MinecraftTextureDelete)
        .await
        .into_iter()
        .find(|entry| entry.entity_id == Some(texture_id))
        .expect("admin texture library delete should write audit");
    let details: Value = serde_json::from_str(&audit.details.unwrap()).unwrap();
    assert_eq!(details["texture_hash"], texture_hash);
    assert_eq!(details["library_status"], "private");
    assert_eq!(details["profile_binding_count"], 1);
}

#[actix_web::test]
async fn admin_texture_library_delete_published_texture_hides_public_library_entry() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let owner_access = register_user!(app, "libpubdel", "libpubdel@example.com", "password1234");
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &owner_access,
        "Delete Published",
        image::Rgba([20, 110, 190, 255]),
    )
    .await;
    let texture = minecraft_texture::Entity::find_by_id(texture_id)
        .one(state.writer_db())
        .await
        .unwrap()
        .expect("published texture should exist");
    let texture_hash = texture_blob_repo::find_by_id(state.writer_db(), texture.blob_id)
        .await
        .unwrap()
        .unwrap()
        .hash;

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let public_list: Value = test::read_body_json(resp).await;
    assert_eq!(public_list["data"]["total"], 1);

    let all_items = wardrobe_item::Entity::find()
        .all(state.writer_db())
        .await
        .unwrap();
    eprintln!(
        "PRE_DELETE_DEBUG: texture_id={texture_id} items={:?}",
        all_items
            .iter()
            .map(|item| item.texture_id)
            .collect::<Vec<_>>()
    );
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/admin/texture-library/textures/{texture_id}"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures?keyword={}",
            &texture_hash[..16]
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let hidden_public_list: Value = test::read_body_json(resp).await;
    assert_eq!(hidden_public_list["data"]["total"], 0);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let audit = common::audit_entries(&state, audit::AuditAction::MinecraftTextureDelete)
        .await
        .into_iter()
        .find(|entry| entry.entity_id == Some(texture_id))
        .expect("published texture delete should write audit");
    let details: Value = serde_json::from_str(&audit.details.unwrap()).unwrap();
    assert_eq!(details["library_status"], "published");
    assert_eq!(details["profile_binding_count"], 0);
}

#[actix_web::test]
async fn admin_texture_library_delete_enforces_scope_and_not_found_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let texture_operator_access = create_operator_user(
        &app,
        &admin_access,
        "tdelop",
        "tdelop@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let users_operator_access = create_operator_user(
        &app,
        &admin_access,
        "tdeluser",
        "tdeluser@example.com",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/texture-library/textures/1")
        .to_request();
    let (status, _) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 401);

    let req = crate::common::request::delete()
        .uri("/api/v1/admin/texture-library/textures/1")
        .insert_header(common::bearer_header(&users_operator_access))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "auth.admin_required");

    for texture_id in [0, 9_999_999] {
        let req = crate::common::request::delete()
            .uri(&format!(
                "/api/v1/admin/texture-library/textures/{texture_id}"
            ))
            .insert_header(common::bearer_header(&texture_operator_access))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 404);
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "texture_library.texture_not_found");
    }
}

#[actix_web::test]
async fn texture_library_reports_require_login_and_follow_moderation_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let texture_operator_access = create_operator_user(
        &app,
        &admin_access,
        "report-reviewer",
        "report-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.texture_library"],
    )
    .await;
    let users_operator_access = create_operator_user(
        &app,
        &admin_access,
        "reportuserop",
        "report-users-reviewer@example.com",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;
    let publisher_access = register_user!(
        app,
        "reportpublisher",
        "report-publisher@example.com",
        "password1234"
    );
    let reporter_access = register_user!(
        app,
        "reporter",
        "texture-reporter@example.com",
        "password1234"
    );
    let second_reporter_access = register_user!(
        app,
        "secondreporter",
        "texture-second-reporter@example.com",
        "password1234"
    );
    let reject_reporter_access = register_user!(
        app,
        "rejectreporter",
        "texture-reject-reporter@example.com",
        "password1234"
    );
    let unpublish_reporter_access = register_user!(
        app,
        "unpubreporter",
        "texture-unpublish-reporter@example.com",
        "password1234"
    );

    let (reported_texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Report Target",
        image::Rgba([201, 41, 82, 255]),
    )
    .await;
    let (reject_texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Reject Target",
        image::Rgba([202, 42, 83, 255]),
    )
    .await;
    let (unpublish_texture_id, unpublish_texture_id_round) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Unpublish Target",
        image::Rgba([203, 43, 84, 255]),
    )
    .await;

    let private_skin = png_texture_with_color(64, 64, image::Rgba([204, 44, 85, 255]));
    let (content_type, body) =
        texture_multipart_body_with_name(Some("default"), Some("Private Target"), &private_skin);
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&publisher_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let private_upload_body: Value = test::read_body_json(resp).await;
    let private_texture_id = private_upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/texture-library/textures/{reported_texture_id}/reports"
        ))
        .set_json(serde_json::json!({
            "reason": "inappropriate",
            "message": "must sign in"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        private_texture_id,
        "broken",
        "private texture should not be reportable"
    );
    assert_eq!(resp.status(), 400);
    let private_report_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        private_report_body["code"],
        "texture_report.texture_not_reportable"
    );

    let resp = post_texture_report_req!(
        app,
        &publisher_access,
        reported_texture_id,
        "spam",
        "self report"
    );
    assert_eq!(resp.status(), 400);
    let self_report_body: Value = test::read_body_json(resp).await;
    assert_eq!(
        self_report_body["code"],
        "texture_report.self_report_not_allowed"
    );

    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        reported_texture_id,
        "copyright",
        "copied texture"
    );
    assert_eq!(resp.status(), 200);
    let report_body: Value = test::read_body_json(resp).await;
    let report_id = report_body["data"]["id"].as_i64().unwrap();
    assert_eq!(report_body["data"]["texture_id"], reported_texture_id);
    assert_eq!(report_body["data"]["reason"], "copyright");
    assert_eq!(report_body["data"]["message"], "copied texture");
    assert_eq!(report_body["data"]["status"], "pending");
    assert_eq!(report_body["data"]["texture"]["id"], reported_texture_id);
    assert_eq!(report_body["data"]["reporter"]["name"], "reporter");
    assert!(report_body["data"]["handler"].is_null());

    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        reported_texture_id,
        "copyright",
        "duplicate pending"
    );
    assert_eq!(resp.status(), 400);
    let duplicate_body: Value = test::read_body_json(resp).await;
    assert_eq!(duplicate_body["code"], "texture_report.pending_exists");

    let resp = post_texture_report_req!(
        app,
        &second_reporter_access,
        reported_texture_id,
        "spam",
        "also suspicious"
    );
    assert_eq!(resp.status(), 200);
    let second_report_body: Value = test::read_body_json(resp).await;
    let second_report_id = second_report_body["data"]["id"].as_i64().unwrap();
    assert_eq!(second_report_body["data"]["status"], "pending");

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        "/api/v1/admin/texture-library/reports?limit=20&status=pending&reason=copyright"
    );
    assert_eq!(resp.status(), 200);
    let pending_copyright_body: Value = test::read_body_json(resp).await;
    assert_eq!(pending_copyright_body["data"]["total"], 1);
    assert_eq!(pending_copyright_body["data"]["items"][0]["id"], report_id);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&users_operator_access))
        .set_json(serde_json::json!({ "admin_note": "blocked" }))
        .to_request();
    let (status, body) = crate::common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "auth.admin_required");

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "admin_note": "confirmed copied" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let accepted_body: Value = test::read_body_json(resp).await;
    assert_eq!(accepted_body["data"]["id"], report_id);
    assert_eq!(accepted_body["data"]["status"], "accepted");
    assert_eq!(accepted_body["data"]["admin_note"], "confirmed copied");
    assert_eq!(accepted_body["data"]["handler"]["name"], "report-reviewer");
    assert_eq!(
        accepted_body["data"]["texture"]["library_status"],
        "private"
    );
    assert!(accepted_body["data"]["handled_at"].as_str().is_some());

    let resp = list_wardrobe_textures_req!(
        app,
        &publisher_access,
        "/api/v1/wardrobe/textures?limit=100"
    );
    assert_eq!(resp.status(), 200);
    let wardrobe_body: Value = test::read_body_json(resp).await;
    let accepted_texture = wardrobe_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == reported_texture_id)
        .expect("publisher wardrobe should still include the unpublished texture");
    assert_eq!(accepted_texture["library_status"], "private");
    assert_eq!(accepted_texture["library_review_note"], "confirmed copied");

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures/{reported_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/reject"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "admin_note": "too late" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let handled_again_body: Value = test::read_body_json(resp).await;
    assert_eq!(handled_again_body["code"], "texture_report.not_pending");

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        &format!("/api/v1/admin/texture-library/reports/{second_report_id}")
    );
    assert_eq!(resp.status(), 200);
    let second_after_accept_body: Value = test::read_body_json(resp).await;
    assert_eq!(second_after_accept_body["data"]["status"], "pending");
    assert_eq!(
        second_after_accept_body["data"]["texture"]["library_status"],
        "private"
    );

    let resp = post_texture_report_req!(
        app,
        &reject_reporter_access,
        reject_texture_id,
        "misleading",
        "wrong tags"
    );
    assert_eq!(resp.status(), 200);
    let reject_report_body: Value = test::read_body_json(resp).await;
    let reject_report_id = reject_report_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{reject_report_id}/reject"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "admin_note": "looks fine" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let rejected_body: Value = test::read_body_json(resp).await;
    assert_eq!(rejected_body["data"]["status"], "rejected");
    assert_eq!(
        rejected_body["data"]["texture"]["library_status"],
        "published"
    );

    let req = crate::common::request::get()
        .uri(&format!(
            "/api/v1/texture-library/textures/{reject_texture_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let resp = post_texture_report_req!(
        app,
        &unpublish_reporter_access,
        unpublish_texture_id,
        "offensive",
        "bad content"
    );
    assert_eq!(resp.status(), 200);
    let unpublish_report_body: Value = test::read_body_json(resp).await;
    let unpublish_report_id = unpublish_report_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{unpublish_texture_id_round}/unpublish"
        ))
        .insert_header(common::bearer_header(&texture_operator_access))
        .set_json(serde_json::json!({ "review_note": "direct moderation takedown" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let unpublished_body: Value = test::read_body_json(resp).await;
    assert_eq!(unpublished_body["data"]["library_status"], "private");

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        &format!("/api/v1/admin/texture-library/reports/{unpublish_report_id}")
    );
    assert_eq!(resp.status(), 200);
    let auto_accepted_body: Value = test::read_body_json(resp).await;
    assert_eq!(auto_accepted_body["data"]["status"], "accepted");
    assert_eq!(
        auto_accepted_body["data"]["admin_note"],
        "direct moderation takedown"
    );
    assert_eq!(
        auto_accepted_body["data"]["handler"]["name"],
        "report-reviewer"
    );
    assert!(auto_accepted_body["data"]["handled_at"].as_str().is_some());

    let resp = admin_list_texture_reports_req!(
        app,
        &texture_operator_access,
        &format!(
            "/api/v1/admin/texture-library/reports?status=accepted&texture_id={unpublish_texture_id}"
        )
    );
    assert_eq!(resp.status(), 200);
    let accepted_reports_body: Value = test::read_body_json(resp).await;
    assert_eq!(accepted_reports_body["data"]["total"], 1);
    assert_eq!(
        accepted_reports_body["data"]["items"][0]["id"],
        unpublish_report_id
    );

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let report_create_count =
        common::audit_entries(&state, audit::AuditAction::MinecraftTextureReportCreate)
            .await
            .len();
    assert_eq!(report_create_count, 4);
    let report_accept_count =
        common::audit_entries(&state, audit::AuditAction::MinecraftTextureReportAccept)
            .await
            .len();
    assert_eq!(
        report_accept_count, 1,
        "direct texture unpublish should update pending reports without fabricating a report accept audit entry"
    );
}

#[actix_web::test]
async fn wardrobe_texture_api_rejects_invalid_upload_and_auth_edges() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let access = setup_admin!(app);
    let profile_id = create_profile!(&app, &access, "WardrobeEdges");

    let req = crate::common::request::get()
        .uri("/api/v1/wardrobe/textures")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let req = crate::common::request::delete()
        .uri("/api/v1/wardrobe/textures/1")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401);

    let (content_type, body) = texture_multipart_body(None, &png_texture(64, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/elytra")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let (content_type, body) = texture_multipart_body(None, &png_texture(63, 64));
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let (content_type, body) = texture_multipart_body_without_file();
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let (content_type, body) =
        texture_multipart_body_with_file_content_type(None, &png_texture(64, 64), "text/plain");
    let req = crate::common::request::post()
        .uri("/api/v1/wardrobe/textures/skin")
        .insert_header(common::bearer_header(&access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::delete()
        .uri("/api/v1/wardrobe/textures/-1")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::delete()
        .uri("/api/v1/wardrobe/textures/999999")
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .set_json(serde_json::json!({ "texture_id": 0 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let user_access = register_user!(
        app,
        "wardrobe-delete",
        "wardrobe-delete-user@example.com",
        "password1234"
    );
    let user_skin = png_texture_with_color(64, 64, image::Rgba([9, 10, 11, 255]));
    let resp = upload_wardrobe_texture_req!(app, &user_access, "skin", None, &user_skin);
    assert_eq!(resp.status(), 200);
    let user_upload_body: Value = test::read_body_json(resp).await;
    let user_texture_id = user_upload_body["data"]["id"].as_i64().unwrap();
    let user_texture_hash = user_upload_body["data"]["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{user_texture_id}"))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    // The user's texture is private and unbound: the byte route refuses the
    // hash to everyone, including the admin.
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{user_texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{user_texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{user_texture_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::delete()
        .uri(&format!("/api/v1/wardrobe/textures/{user_texture_id}"))
        .insert_header(common::bearer_header(&user_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn wardrobe_texture_binding_enforces_owner_profile_and_type_boundaries() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);
    let admin_access = setup_admin!(app);
    let admin_profile = create_profile!(&app, &admin_access, "OwnerSkin");
    let user_access = register_user!(
        app,
        "wardrobe-user",
        "wardrobe-user@example.com",
        "password1234"
    );
    let user_profile = create_profile!(&app, &user_access, "OtherOwner");

    let resp = upload_wardrobe_texture_req!(
        app,
        &user_access,
        "skin",
        Some("slim"),
        &png_texture(64, 64)
    );
    assert_eq!(resp.status(), 200);
    let user_upload_body: Value = test::read_body_json(resp).await;
    let other_user_texture_id = user_upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{admin_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": other_user_texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let resp = upload_wardrobe_texture_req!(
        app,
        &admin_access,
        "cape",
        Some("slim"),
        &png_texture(22, 17)
    );
    assert_eq!(resp.status(), 200);
    let admin_cape_body: Value = test::read_body_json(resp).await;
    let admin_cape_id = admin_cape_body["data"]["id"].as_i64().unwrap();
    assert_eq!(admin_cape_body["data"]["texture_model"], "default");

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{admin_profile}/textures/skin"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": admin_cape_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{user_profile}/textures/cape"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": admin_cape_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{admin_profile}/textures/elytra"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "texture_id": admin_cape_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn yggdrasil_texture_by_hash_judges_binding_and_publication_not_visibility() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let access = setup_admin!(app);
    let profile_id = create_profile!(app, &access, "ByteJudge");
    let login = ygg_login!(app, "admin@example.com", "byte-judge-client");

    // Protocol uploads default to Private and bind immediately: the bound
    // private hash serves despite its Private visibility.
    let bound_png = png_texture_with_color(64, 64, image::Rgba([91, 0, 10, 255]));
    let resp = upload_texture_req!(
        app,
        &login.access_token,
        &profile_id,
        "skin",
        None,
        &bound_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let bound_hash = texture_hash_from_property(&textures, "SKIN").to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{bound_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|value| value.to_str().ok())
        .expect("texture response should include etag")
        .to_owned();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{bound_hash}"))
        .insert_header((header::IF_NONE_MATCH, etag))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 304);

    // A private texture with no binding and no publication is not served:
    // plain 404 without cacheable headers.
    let unbound_png = png_texture_with_color(64, 64, image::Rgba([92, 0, 11, 255]));
    let resp = upload_wardrobe_texture_req!(app, &access, "skin", Some("default"), &unbound_png);
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let unbound_hash = body["data"]["hash"].as_str().unwrap().to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{unbound_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(
        resp.headers().get(header::CACHE_CONTROL).is_none(),
        "rejected textures must not carry cacheable headers"
    );

    // The judgment runs per request, so unbinding the slot revokes the only
    // grant of the hash that a moment ago served from a warm byte cache.
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{bound_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn user_library_withdrawal_keeps_the_texture_wearable() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access =
        register_user!(app, "wearpub", "wear-publisher@example.com", "password1234");

    // The same file dedupes onto the published wardrobe texture, so the
    // library texture ends up bound to the publisher's profile.
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Wear Target",
        image::Rgba([93, 0, 12, 255]),
    )
    .await;
    let wear_png = png_texture_with_color(64, 64, image::Rgba([93, 0, 12, 255]));
    let profile_id = create_profile!(app, &publisher_access, "Wearer");
    let publisher_login = ygg_login!(app, "wear-publisher@example.com", "wear-client");
    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &wear_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let worn_hash = texture_hash_from_property(&textures, "SKIN").to_string();

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Self-withdrawal only leaves the library; the binding — and with it the
    // protocol consumption grant — stays intact.
    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "wearing must survive self-withdrawal");
}

#[actix_web::test]
async fn admin_unpublish_releases_profile_bindings_and_audits_the_count() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "unpubwear",
        "unpublish-wear@example.com",
        "password1234"
    );

    let (texture_id, round_id) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Unpublish Wear Target",
        image::Rgba([203, 43, 84, 255]),
    )
    .await;
    let worn_png = png_texture_with_color(64, 64, image::Rgba([203, 43, 84, 255]));
    let profile_id = create_profile!(app, &publisher_access, "UnpublishWearer");
    let publisher_login = ygg_login!(app, "unpublish-wear@example.com", "unpublish-wear-client");
    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &worn_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let worn_hash = texture_hash_from_property(&textures, "SKIN").to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Admin unpublish closes the loop: the takedown releases the binding in
    // the same transaction, so the hash stops being served even though the
    // byte cache was just warmed by the 200 above.
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{round_id}/unpublish"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "violating content" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());

    // The takedown is a moderation action, not a wardrobe deletion: the
    // texture stays collected, only unwearable.
    let resp = list_wardrobe_textures_req!(
        app,
        &publisher_access,
        "/api/v1/wardrobe/textures?limit=100"
    );
    assert_eq!(resp.status(), 200);
    let wardrobe_body: Value = test::read_body_json(resp).await;
    let item = wardrobe_body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == texture_id)
        .expect("publisher wardrobe should still include the unpublished texture");
    assert_eq!(item["library_status"], "private");

    // The withdrawal blocks new bindings: a straight rebind attempt and a
    // same-PNG re-upload (which would reuse the withdrawn texture row) are
    // both refused, so the takedown cannot be undone by equipping again.
    let req = crate::common::request::put()
        .uri(&format!(
            "/api/v1/profiles/minecraft/{profile_id}/textures/skin"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "texture_id": texture_id }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let rebind_body: Value = test::read_body_json(resp).await;
    assert_eq!(rebind_body["code"], "wardrobe.texture_library_withdrawn");

    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &worn_png
    );
    assert_eq!(resp.status(), 403);
    let reupload_body: Value = test::read_body_json(resp).await;
    assert_eq!(reupload_body["error"], "ForbiddenOperationException");

    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404, "the hash must stay unserved");

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let entry = audit_entry(&state, audit::AuditAction::MinecraftTextureLibraryUnpublish).await;
    let details: Value = serde_json::from_str(entry.details.as_ref().unwrap())
        .expect("unpublish audit details should be json");
    assert_eq!(details["released_profile_binding_count"], 1);
}

#[actix_web::test]
async fn accepted_report_releases_bindings_of_self_withdrawn_texture() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "wdrepport",
        "withdraw-report-publisher@example.com",
        "password1234"
    );
    let reporter_access = register_user!(
        app,
        "wdrepreporter",
        "withdraw-report-reporter@example.com",
        "password1234"
    );

    let wear_color = image::Rgba([205, 44, 86, 255]);
    let (texture_id, _) = publish_test_library_texture(
        &app,
        &admin_access,
        &publisher_access,
        "Withdraw Report Target",
        wear_color,
    )
    .await;
    let resp = post_texture_report_req!(
        app,
        &reporter_access,
        texture_id,
        "copyright",
        "stolen work"
    );
    assert_eq!(resp.status(), 200);
    let report_body: Value = test::read_body_json(resp).await;
    let report_id = report_body["data"]["id"].as_i64().unwrap();

    // The publisher binds the published texture (the same file dedupes onto
    // the wardrobe row) and then self-withdraws it from the library — the
    // binding, and with it the serving grant, survives the self-withdrawal.
    let wear_png = png_texture_with_color(64, 64, wear_color);
    let profile_id = create_profile!(app, &publisher_access, "WithdrawRptr");
    let publisher_login = ygg_login!(
        app,
        "withdraw-report-publisher@example.com",
        "withdraw-report-client"
    );
    let resp = upload_texture_req!(
        app,
        &publisher_login.access_token,
        &profile_id,
        "skin",
        None,
        &wear_png
    );
    assert_eq!(resp.status(), 204);
    let textures = profile_textures!(app, &profile_id);
    let worn_hash = texture_hash_from_property(&textures, "SKIN").to_string();
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::delete()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Accepting the report is the verdict that the content is violating: the
    // loop closes even though the addressed round was already withdrawn —
    // the binding is released and the hash stops serving.
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/reports/{report_id}/accept"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "admin_note": "confirmed stolen" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::get()
        .uri(&format!("/api/yggdrasil/textures/{worn_hash}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
    assert!(resp.headers().get(header::CACHE_CONTROL).is_none());
}

#[actix_web::test]
async fn texture_preview_by_hash_follows_the_serving_judgment() {
    // Isolated storage, as in `texture_preview_responses_support_etag_revalidation`:
    // preview objects are shared by hash across processes, so the 202
    // cold-cache start must not see an object another process wrote.
    let (state, _storage_guard) = setup_yggdrasil_with_isolated_storage().await;
    let app = create_test_app!(state.clone());
    let admin_access = setup_admin!(app);
    let publisher_access = register_user!(
        app,
        "prevpub",
        "preview-publisher@example.com",
        "password1234"
    );

    let resp = upload_wardrobe_texture_req!(
        app,
        &publisher_access,
        "skin",
        Some("default"),
        &png_texture_with_color(64, 64, image::Rgba([94, 0, 13, 255]))
    );
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let texture_id = body["data"]["id"].as_i64().unwrap();
    let hash = body["data"]["hash"].as_str().unwrap().to_string();
    let preview_url = aster_yggdrasil::services::texture::current_texture_preview_url(
        state.runtime_config(),
        &hash,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureType::Skin,
        aster_yggdrasil::types::yggdrasil::MinecraftTextureModel::Default,
    )
    .expect("skin hash must map to a preview url");

    // Private and unbound: no preview is generated or served.
    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);

    // Publication grants consumption: the preview flow runs end to end.
    let req = crate::common::request::patch()
        .uri(&format!("/api/v1/wardrobe/textures/{texture_id}"))
        .insert_header(common::bearer_header(&publisher_access))
        .set_json(serde_json::json!({ "visibility": "public" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/wardrobe/textures/{texture_id}/library-submission"
        ))
        .insert_header(common::bearer_header(&publisher_access))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    let round_id = body["data"]["library_round_id"].as_i64().unwrap();
    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/admin/texture-library/rounds/{round_id}/approve"
        ))
        .insert_header(common::bearer_header(&admin_access))
        .set_json(serde_json::json!({ "review_note": "publish for preview" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 202, "cache miss must enqueue the render");
    assert_eq!(common::run_due_tasks(&state).await, 1);
    let req = crate::common::request::get().uri(&preview_url).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body = test::read_body(resp).await;
    assert!(body.starts_with(b"\x89PNG"), "preview must be a PNG");
}

fn texture_multipart_body(model: Option<&str>, png: &[u8]) -> (String, Vec<u8>) {
    texture_multipart_body_with_options(model, None, png, "image/png")
}

fn texture_multipart_body_with_visibility(
    model: Option<&str>,
    visibility: Option<&str>,
    png: &[u8],
) -> (String, Vec<u8>) {
    texture_multipart_body_with_options(model, visibility, png, "image/png")
}

fn texture_multipart_body_with_name(
    model: Option<&str>,
    name: Option<&str>,
    png: &[u8],
) -> (String, Vec<u8>) {
    let boundary = format!("boundary-{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    if let Some(model) = model {
        extend_ascii(&mut body, &format!("--{boundary}\r\n"));
        extend_ascii(
            &mut body,
            "Content-Disposition: form-data; name=\"model\"\r\n\r\n",
        );
        extend_ascii(&mut body, model);
        extend_ascii(&mut body, "\r\n");
    }
    if let Some(name) = name {
        extend_ascii(&mut body, &format!("--{boundary}\r\n"));
        extend_ascii(
            &mut body,
            "Content-Disposition: form-data; name=\"name\"\r\n\r\n",
        );
        extend_ascii(&mut body, name);
        extend_ascii(&mut body, "\r\n");
    }
    extend_ascii(&mut body, &format!("--{boundary}\r\n"));
    extend_ascii(
        &mut body,
        "Content-Disposition: form-data; name=\"file\"; filename=\"texture.png\"\r\n",
    );
    extend_ascii(&mut body, "Content-Type: image/png\r\n\r\n");
    body.extend_from_slice(png);
    extend_ascii(&mut body, "\r\n");
    extend_ascii(&mut body, &format!("--{boundary}--\r\n"));
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn texture_multipart_body_with_file_content_type(
    model: Option<&str>,
    png: &[u8],
    file_content_type: &str,
) -> (String, Vec<u8>) {
    texture_multipart_body_with_options(model, None, png, file_content_type)
}

fn texture_multipart_body_with_options(
    model: Option<&str>,
    visibility: Option<&str>,
    png: &[u8],
    file_content_type: &str,
) -> (String, Vec<u8>) {
    let boundary = format!("boundary-{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    if let Some(model) = model {
        extend_ascii(&mut body, &format!("--{boundary}\r\n"));
        extend_ascii(
            &mut body,
            "Content-Disposition: form-data; name=\"model\"\r\n\r\n",
        );
        extend_ascii(&mut body, model);
        extend_ascii(&mut body, "\r\n");
    }
    if let Some(visibility) = visibility {
        extend_ascii(&mut body, &format!("--{boundary}\r\n"));
        extend_ascii(
            &mut body,
            "Content-Disposition: form-data; name=\"visibility\"\r\n\r\n",
        );
        extend_ascii(&mut body, visibility);
        extend_ascii(&mut body, "\r\n");
    }
    extend_ascii(&mut body, &format!("--{boundary}\r\n"));
    extend_ascii(
        &mut body,
        "Content-Disposition: form-data; name=\"file\"; filename=\"texture.png\"\r\n",
    );
    extend_ascii(
        &mut body,
        &format!("Content-Type: {file_content_type}\r\n\r\n"),
    );
    body.extend_from_slice(png);
    extend_ascii(&mut body, "\r\n");
    extend_ascii(&mut body, &format!("--{boundary}--\r\n"));
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn texture_multipart_body_without_file() -> (String, Vec<u8>) {
    let boundary = format!("boundary-{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    extend_ascii(&mut body, &format!("--{boundary}\r\n"));
    extend_ascii(
        &mut body,
        "Content-Disposition: form-data; name=\"model\"\r\n\r\n",
    );
    extend_ascii(&mut body, "slim\r\n");
    extend_ascii(&mut body, &format!("--{boundary}--\r\n"));
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn decode_textures_property(profile_body: &Value) -> Value {
    let textures_property = profile_body["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|property| property["name"] == "textures")
        .expect("textures property should exist");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(textures_property["value"].as_str().unwrap())
        .expect("textures property should be valid base64");
    serde_json::from_slice(&decoded).expect("textures property should be valid json")
}

fn assert_default_skin_textures(
    textures: &Value,
    profile_id: &str,
    profile_name: &str,
) -> &'static str {
    assert_eq!(textures["profileId"], profile_id);
    assert_eq!(textures["profileName"], profile_name);
    let skin = &textures["textures"]["SKIN"];
    let texture_url = skin["url"].as_str().expect("default skin should have url");
    assert!(texture_url.starts_with("http://localhost/api/yggdrasil/textures/"));
    let hash = texture_url
        .rsplit('/')
        .next()
        .expect("default skin texture url should end with hash");
    let expected_hash = expected_default_skin_hash(profile_id);
    assert_eq!(hash, expected_hash);
    if expected_hash == DEFAULT_ALEX_SKIN_HASH {
        assert_eq!(skin["metadata"]["model"], "slim");
    } else {
        assert!(skin.get("metadata").is_none() || skin["metadata"].is_null());
    }
    expected_hash
}

fn assert_default_skin_metadata(
    texture: &Value,
    profile_id: &str,
    profile_name: &str,
    expected_hash: &str,
) {
    assert_eq!(texture["id"], 0);
    assert_eq!(texture["profile_uuid"], profile_id);
    assert_eq!(texture["profile_name"], profile_name);
    assert_eq!(texture["hash"], expected_hash);
    assert_eq!(texture["texture_type"], "skin");
    assert_eq!(texture["visibility"], "public");
    assert_eq!(texture["mime_type"], "image/png");
    assert_eq!(texture["source"], "default");
    assert!(texture["file_size"].as_i64().unwrap() > 0);
    assert!(texture["width"].as_i64().unwrap() > 0);
    assert!(texture["height"].as_i64().unwrap() > 0);
    assert_eq!(
        texture["url"],
        format!("http://localhost/api/yggdrasil/textures/{expected_hash}")
    );
    if expected_hash == DEFAULT_ALEX_SKIN_HASH {
        assert_eq!(texture["texture_model"], "slim");
    } else {
        assert_eq!(texture["texture_model"], "default");
    }
}

fn expected_default_skin_hash(profile_id: &str) -> &'static str {
    let uuid = uuid::Uuid::parse_str(profile_id).expect("profile id should parse as UUID");
    if uuid.as_u128() & 1 == 1 {
        DEFAULT_ALEX_SKIN_HASH
    } else {
        DEFAULT_STEVE_SKIN_HASH
    }
}

fn texture_hash_from_property<'a>(textures: &'a Value, key: &str) -> &'a str {
    textures["textures"][key]["url"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .expect("texture url should end with hash")
}

fn verify_property_signature(public_key_pem: &str, value: &str, signature: &str) {
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;

    let public_key = rsa::PublicKey::from_public_key_pem(public_key_pem)
        .expect("metadata public key should parse");
    let verifying_key = rsa::pkcs1v15::VerifyingKey::<sha1::Sha1>::new(public_key);
    let signature_bytes = base64::engine::general_purpose::STANDARD
        .decode(signature)
        .expect("signature should be base64");
    let signature = rsa::pkcs1v15::Signature::try_from(signature_bytes.as_slice())
        .expect("signature bytes should parse");
    verifying_key
        .verify(value.as_bytes(), &signature)
        .expect("profile property signature should verify");
}

fn extend_ascii(target: &mut Vec<u8>, value: &str) {
    target.extend_from_slice(value.as_bytes());
}
