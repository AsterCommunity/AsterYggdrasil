//! Integration tests for Yggdrasil launcher authentication.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: fixture counters and sizes use literal constants far below any bound; assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]

#[macro_use]
mod common;

use actix_web::test;
use aster_yggdrasil::config::site_url::PUBLIC_SITE_URL;
use aster_yggdrasil::services::ops::audit;
use base64::Engine;
use serde_json::Value;
use std::io::Cursor;

const DEFAULT_STEVE_SKIN_HASH: &str =
    "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";

const DEFAULT_ALEX_SKIN_HASH: &str =
    "394b483392052fb28d6271c736ba0df0394223c93b6348f1f1d135fdb7412daa";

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
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(owner_access))
        .insert_header(("Content-Type", content_type))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 200);
    let upload_body: Value = test::read_body_json(resp).await;
    let texture_id = upload_body["data"]["id"].as_i64().unwrap();

    let req = crate::common::request::post()
        .uri(&format!(
            "/api/v1/me/wardrobe/textures/{texture_id}/library-submission"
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
            .uri("/api/v1/me/minecraft-profiles")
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
            .uri(&format!("/api/v1/me/wardrobe/textures/{}", $texture_type))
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
            .uri("/api/v1/me/texture-reports")
            .insert_header(common::bearer_header($access_token))
            .set_json(serde_json::json!({
                "texture_id": $texture_id,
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
    assert_eq!(texture["mime_type"], "image/png");
    assert_eq!(texture["source"], "default");
    assert!(texture["file_size"].as_i64().unwrap() > 0);
    assert!(texture["width"].as_i64().unwrap() > 0);
    assert!(texture["height"].as_i64().unwrap() > 0);
    assert_eq!(
        texture["url"],
        format!("/api/v1/texture-images/{expected_hash}")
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

#[path = "test_yggdrasil/admin.rs"]
mod admin;
#[path = "test_yggdrasil/audit_flow.rs"]
mod audit_flow;
#[path = "test_yggdrasil/ban.rs"]
mod ban;
#[path = "test_yggdrasil/default_skin.rs"]
mod default_skin;
#[path = "test_yggdrasil/join.rs"]
mod join;
#[path = "test_yggdrasil/library.rs"]
mod library;
#[path = "test_yggdrasil/library_admin.rs"]
mod library_admin;
#[path = "test_yggdrasil/library_reports.rs"]
mod library_reports;
#[path = "test_yggdrasil/metadata.rs"]
mod metadata;
#[path = "test_yggdrasil/minecraft_services.rs"]
mod minecraft_services;
#[path = "test_yggdrasil/profile.rs"]
mod profile;
#[path = "test_yggdrasil/rate_limit.rs"]
mod rate_limit;
#[path = "test_yggdrasil/session.rs"]
mod session;
#[path = "test_yggdrasil/session_forward.rs"]
mod session_forward;
#[path = "test_yggdrasil/session_forward_budget.rs"]
mod session_forward_budget;
#[path = "test_yggdrasil/signature.rs"]
mod signature;
#[path = "test_yggdrasil/texture.rs"]
mod texture;
#[path = "test_yggdrasil/texture_cache.rs"]
mod texture_cache;
#[path = "test_yggdrasil/texture_images.rs"]
mod texture_images;
#[path = "test_yggdrasil/user_groups.rs"]
mod user_groups;
#[path = "test_yggdrasil/wardrobe.rs"]
mod wardrobe;
#[path = "test_yggdrasil/wardrobe_upload.rs"]
mod wardrobe_upload;

#[actix_web::test]
async fn yggdrasil_authserver_rejects_blank_request_fields() {
    let state = setup_yggdrasil().await;
    let app = create_test_app!(state);

    // Every authserver handler validates its request body before touching
    // credentials; a blank required field is a 400 IllegalArgumentException.
    for (uri, body) in [
        (
            "/api/yggdrasil/authserver/authenticate",
            serde_json::json!({
                "username": "   ",
                "password": "password1234",
                "agent": { "name": "Minecraft", "version": 1 }
            }),
        ),
        (
            "/api/yggdrasil/authserver/refresh",
            serde_json::json!({ "accessToken": "  " }),
        ),
        (
            "/api/yggdrasil/authserver/validate",
            serde_json::json!({ "accessToken": "" }),
        ),
        (
            "/api/yggdrasil/authserver/invalidate",
            serde_json::json!({ "accessToken": "  " }),
        ),
        (
            "/api/yggdrasil/authserver/signout",
            serde_json::json!({ "username": "admin@example.com", "password": "  " }),
        ),
    ] {
        let req = crate::common::request::post()
            .uri(uri)
            .set_json(body)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "blank fields must reject {uri}");
        let body: Value = test::read_body_json(resp).await;
        assert_eq!(body["error"], "IllegalArgumentException", "for {uri}");
    }
}
