//! Who may administer whom, through the admin routes: an operator with the users permission
//! manages ordinary users only (never an administrator, another operator or itself, never a role
//! or a permission, and it creates ordinary users only), has no settings access, and
//! administrators manage each other. The same holds for the resources an account owns: an
//! operator renames, deletes and strips the profiles and textures of ordinary users only.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use std::io::Cursor;

use actix_web::http::StatusCode;
use aster_yggdrasil::config::site_url::PUBLIC_SITE_URL;
use aster_yggdrasil::entities::{minecraft_profile_texture, minecraft_texture};
use aster_yggdrasil::runtime::AppState;
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde_json::{Value, json};

use common::request::answer;

const USERS: &str = "com.astercosm.yggdrasil.permission.admin.users";
const SETTINGS: &str = "com.astercosm.yggdrasil.permission.admin.settings";
const PROFILES: &str = "com.astercosm.yggdrasil.permission.admin.profiles";
const TEXTURE_LIBRARY: &str = "com.astercosm.yggdrasil.permission.admin.texture_library";

/// `method uri` with `body` as `access`: the status and the JSON body.
async fn call<S, B>(
    app: &S,
    access: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let mut req = common::request::default()
        .method(actix_web::http::Method::from_bytes(method.as_bytes()).unwrap())
        .uri(uri)
        .insert_header(common::bearer_header(access));
    if let Some(body) = body {
        req = req.set_json(body);
    }
    answer(app, req.to_request()).await
}

/// Creates an account of `role` (with `scopes` for an operator) as the administrator `admin`:
/// its id.
async fn create<S, B>(app: &S, admin: &str, username: &str, role: &str, scopes: &[&str]) -> i64
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let (status, body) = call(
        app,
        admin,
        "POST",
        "/api/v1/admin/users",
        Some(json!({
            "username": username,
            "email": format!("{username}@example.test"),
            "password": "password1234",
            "role": role,
            "operator_scopes": scopes,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["data"]["user"]["id"].as_i64().expect("an account id")
}

/// An administrator, a second administrator, an operator with the users permission (signed in),
/// another operator and an ordinary user.
struct Staff {
    admin: String,
    other_admin: i64,
    operator: String,
    operator_id: i64,
    other_operator: i64,
    user: i64,
}

async fn staff<S, B>(app: &S) -> Staff
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let admin = setup_admin!(app);
    let other_admin = create(app, &admin, "second_admin", "admin", &[]).await;
    let operator_id = create(app, &admin, "support_op", "operator", &[USERS]).await;
    let other_operator = create(app, &admin, "other_op", "operator", &[USERS]).await;
    let user = create(app, &admin, "plain_user", "user", &[]).await;
    let operator = login_user!(app, "support_op", "password1234");
    Staff {
        admin,
        other_admin,
        operator,
        operator_id,
        other_operator,
        user,
    }
}

/// Every write the operator may not do to an account, as `(method, uri, body)`.
fn writes_to(id: i64) -> Vec<(&'static str, String, Option<Value>)> {
    vec![
        (
            "PATCH",
            format!("/api/v1/admin/users/{id}"),
            Some(json!({ "email": format!("taken-{id}@example.test") })),
        ),
        (
            "PATCH",
            format!("/api/v1/admin/users/{id}"),
            Some(json!({ "password": "a-new-password-1234" })),
        ),
        (
            "PATCH",
            format!("/api/v1/admin/users/{id}"),
            Some(json!({ "status": "disabled" })),
        ),
        (
            "POST",
            format!("/api/v1/admin/users/{id}/sessions/revoke"),
            None,
        ),
        (
            "POST",
            format!("/api/v1/admin/users/{id}/bans"),
            Some(json!({
                "scopes": ["com.astercosm.yggdrasil.capability.texture.upload"],
                "reason": "rule test",
            })),
        ),
        ("DELETE", format!("/api/v1/admin/users/{id}"), None),
    ]
}

#[actix_web::test]
async fn an_operator_manages_neither_administrators_nor_operators_nor_itself() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let staff = staff(&app).await;

    for target in [
        staff.other_admin,
        1,
        staff.other_operator,
        staff.operator_id,
    ] {
        for (method, uri, body) in writes_to(target) {
            let (status, refused) = call(&app, &staff.operator, method, &uri, body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {refused}");
        }
    }
    // Nothing changed: the administrator's session is still live.
    let (status, me) = call(&app, &staff.admin, "GET", "/api/v1/auth/me", None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
}

#[actix_web::test]
async fn an_operator_manages_an_ordinary_user() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let staff = staff(&app).await;

    // The account goes last: every write before it is on a live account.
    for (method, uri, body) in writes_to(staff.user) {
        let (status, done) = call(&app, &staff.operator, method, &uri, body).await;
        assert!(status.is_success(), "{method} {uri}: {status} {done}");
    }
}

#[actix_web::test]
async fn an_operator_changes_no_role_or_permission_its_own_included() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let staff = staff(&app).await;

    for (target, change) in [
        (staff.operator_id, json!({ "role": "admin" })),
        (staff.operator_id, json!({ "operator_scopes": [USERS] })),
        (
            staff.user,
            json!({ "role": "operator", "operator_scopes": [USERS] }),
        ),
        (staff.user, json!({ "role": "admin" })),
        (staff.other_operator, json!({ "role": "user" })),
    ] {
        let uri = format!("/api/v1/admin/users/{target}");
        let (status, refused) = call(&app, &staff.operator, "PATCH", &uri, Some(change)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {refused}");
    }
    let (status, own) = call(
        &app,
        &staff.admin,
        "GET",
        &format!("/api/v1/admin/users/{}", staff.operator_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(
        own["data"]["role"], "operator",
        "the operator kept its role"
    );
}

#[actix_web::test]
async fn an_operator_creates_ordinary_users_only() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let staff = staff(&app).await;

    for (username, role, scopes) in [
        ("new_admin", "admin", json!([])),
        ("new_op", "operator", json!([USERS])),
    ] {
        let (status, refused) = call(
            &app,
            &staff.operator,
            "POST",
            "/api/v1/admin/users",
            Some(json!({
                "username": username,
                "email": format!("{username}@example.test"),
                "password": "password1234",
                "role": role,
                "operator_scopes": scopes,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}: {refused}");
    }
    let (status, created) = call(
        &app,
        &staff.operator,
        "POST",
        "/api/v1/admin/users",
        Some(json!({
            "username": "new_user",
            "email": "new_user@example.test",
            "password": "password1234",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["data"]["user"]["role"], "user");
}

#[actix_web::test]
async fn operators_have_no_settings_access() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let staff = staff(&app).await;

    for (method, uri) in [
        ("GET", "/api/v1/admin/config"),
        ("GET", "/api/v1/admin/config/schema"),
        ("GET", "/api/v1/admin/yggdrasil/session-forward-servers"),
    ] {
        let (status, refused) = call(&app, &staff.operator, method, uri, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {refused}");
        let (status, listed) = call(&app, &staff.admin, method, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {listed}");
    }
    // The settings permission no longer exists: no one can grant it.
    let (status, refused) = call(
        &app,
        &staff.admin,
        "PATCH",
        &format!("/api/v1/admin/users/{}", staff.operator_id),
        Some(json!({ "operator_scopes": [USERS, SETTINGS] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(refused["code"], "permission.not_registered");
}

#[actix_web::test]
async fn administrators_manage_each_other() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let staff = staff(&app).await;

    let uri = format!("/api/v1/admin/users/{}", staff.other_admin);
    for change in [
        json!({ "email": "renamed-admin@example.test" }),
        json!({ "username": "renamed_admin" }),
        json!({ "password": "another-password-1234" }),
    ] {
        let (status, done) = call(&app, &staff.admin, "PATCH", &uri, Some(change)).await;
        assert_eq!(status, StatusCode::OK, "{done}");
    }
    // Neither administrator is the last: one may demote the other.
    let (status, done) = call(
        &app,
        &staff.admin,
        "PATCH",
        &uri,
        Some(json!({ "role": "user" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
}

/// A texture uploaded to its owner's wardrobe.
struct Upload {
    id: i64,
    hash: String,
}

/// An account's profile wearing `skin`, and a `spare` texture left in the account's wardrobe.
struct Owned {
    profile: String,
    skin: Upload,
    spare: Upload,
}

/// An operator with the profile and texture library permissions (signed in), and the
/// resources of an administrator and of an ordinary user.
struct Resources {
    admin: String,
    operator: String,
    of_admin: Owned,
    of_user: Owned,
}

/// A one-colour 64x64 skin: distinct `shade`s give distinct hashes.
fn skin(shade: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([shade, 64, 32, 255]))
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("a png");
    bytes
}

/// Uploads a `shade` skin to the wardrobe of `access`.
async fn upload<S, B>(app: &S, access: &str, shade: u8) -> Upload
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let boundary = "admin-actor-boundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ndefault\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\n\
         Content-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(&skin(shade));
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let req = common::request::post()
        .uri("/api/v1/me/wardrobe/textures/skin")
        .insert_header(common::bearer_header(access))
        .insert_header((
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        ))
        .set_payload(body)
        .to_request();
    let (status, uploaded) = answer(app, req).await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    Upload {
        id: uploaded["data"]["id"].as_i64().expect("a texture id"),
        hash: uploaded["data"]["hash"]
            .as_str()
            .expect("a texture hash")
            .to_owned(),
    }
}

/// A profile named `name` for `access`, wearing a fresh skin, and a spare wardrobe texture.
async fn owned<S, B>(app: &S, access: &str, name: &str, shade: u8) -> Owned
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let (status, created) = call(
        app,
        access,
        "POST",
        "/api/v1/me/minecraft-profiles",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let profile = created["data"]["id"]
        .as_str()
        .expect("a profile uuid")
        .to_owned();
    let skin = upload(app, access, shade).await;
    let (status, bound) = call(
        app,
        access,
        "PUT",
        &format!("/api/v1/me/minecraft-profiles/{profile}/textures/skin"),
        Some(json!({ "texture_id": skin.id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bound}");
    let spare = upload(app, access, shade.wrapping_add(1)).await;
    Owned {
        profile,
        skin,
        spare,
    }
}

async fn resources<S, B>(app: &S, state: &AppState) -> Resources
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    common::store_setting(state, PUBLIC_SITE_URL.key(), r#"["http://localhost"]"#).await;
    let admin = setup_admin!(app);
    create(
        app,
        &admin,
        "resource_op",
        "operator",
        &[PROFILES, TEXTURE_LIBRARY],
    )
    .await;
    create(app, &admin, "plain_user", "user", &[]).await;
    let operator = login_user!(app, "resource_op", "password1234");
    let user = login_user!(app, "plain_user", "password1234");
    let of_admin = owned(app, &admin, "AdminOwned", 10).await;
    let of_user = owned(app, &user, "UserOwned", 20).await;
    Resources {
        admin,
        operator,
        of_admin,
        of_user,
    }
}

/// Asserts the operator's `method uri` is refused for the administrator's resource.
async fn refused<S, B>(app: &S, operator: &str, method: &str, uri: &str, body: Option<Value>)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let (status, refused) = call(app, operator, method, uri, body).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {refused}");
    assert_eq!(
        refused["code"], "user.management_forbidden",
        "{method} {uri}"
    );
}

async fn texture_exists(state: &AppState, id: i64) -> bool {
    minecraft_texture::Entity::find_by_id(id)
        .one(state.writer_db())
        .await
        .expect("a texture lookup")
        .is_some()
}

async fn bindings_of(state: &AppState, texture: i64) -> u64 {
    minecraft_profile_texture::Entity::find()
        .filter(minecraft_profile_texture::Column::TextureId.eq(texture))
        .count(state.writer_db())
        .await
        .expect("a binding count")
}

#[actix_web::test]
async fn an_operator_renames_the_profiles_of_ordinary_users_only() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let owners = resources(&app, &state).await;

    let admin_profile = format!(
        "/api/v1/admin/minecraft-profiles/{}",
        owners.of_admin.profile
    );
    refused(
        &app,
        &owners.operator,
        "PUT",
        &format!("{admin_profile}/name"),
        Some(json!({ "name": "TakenOver" })),
    )
    .await;
    let (status, kept) = call(&app, &owners.admin, "GET", &admin_profile, None).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["data"]["name"], "AdminOwned");

    let (status, renamed) = call(
        &app,
        &owners.operator,
        "PUT",
        &format!(
            "/api/v1/admin/minecraft-profiles/{}/name",
            owners.of_user.profile
        ),
        Some(json!({ "name": "UserRenamed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["data"]["name"], "UserRenamed");
}

#[actix_web::test]
async fn an_operator_deletes_the_profiles_of_ordinary_users_only() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let owners = resources(&app, &state).await;

    let admin_profile = format!(
        "/api/v1/admin/minecraft-profiles/{}",
        owners.of_admin.profile
    );
    refused(&app, &owners.operator, "DELETE", &admin_profile, None).await;
    let (status, kept) = call(&app, &owners.admin, "GET", &admin_profile, None).await;
    assert_eq!(status, StatusCode::OK, "{kept}");

    let user_profile = format!(
        "/api/v1/admin/minecraft-profiles/{}",
        owners.of_user.profile
    );
    let (status, deleted) = call(&app, &owners.operator, "DELETE", &user_profile, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{deleted}");
    let (status, gone) = call(&app, &owners.admin, "GET", &user_profile, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{gone}");
}

#[actix_web::test]
async fn an_operator_strips_the_profile_textures_of_ordinary_users_only() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let owners = resources(&app, &state).await;

    refused(
        &app,
        &owners.operator,
        "DELETE",
        &format!(
            "/api/v1/admin/minecraft-profiles/{}/textures/skin",
            owners.of_admin.profile
        ),
        None,
    )
    .await;
    assert_eq!(bindings_of(&state, owners.of_admin.skin.id).await, 1);

    let (status, stripped) = call(
        &app,
        &owners.operator,
        "DELETE",
        &format!(
            "/api/v1/admin/minecraft-profiles/{}/textures/skin",
            owners.of_user.profile
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{stripped}");
    assert_eq!(bindings_of(&state, owners.of_user.skin.id).await, 0);
}

#[actix_web::test]
async fn an_operator_deletes_the_textures_of_ordinary_users_only_by_hash() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let owners = resources(&app, &state).await;

    refused(
        &app,
        &owners.operator,
        "DELETE",
        &format!(
            "/api/v1/admin/minecraft-textures/{}",
            owners.of_admin.skin.hash
        ),
        None,
    )
    .await;
    assert!(texture_exists(&state, owners.of_admin.skin.id).await);
    assert_eq!(bindings_of(&state, owners.of_admin.skin.id).await, 1);

    let (status, deleted) = call(
        &app,
        &owners.operator,
        "DELETE",
        &format!(
            "/api/v1/admin/minecraft-textures/{}",
            owners.of_user.skin.hash
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{deleted}");
    assert!(!texture_exists(&state, owners.of_user.skin.id).await);
}

#[actix_web::test]
async fn an_operator_deletes_the_library_textures_of_ordinary_users_only() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let owners = resources(&app, &state).await;

    refused(
        &app,
        &owners.operator,
        "DELETE",
        &format!(
            "/api/v1/admin/texture-library/textures/{}",
            owners.of_admin.spare.id
        ),
        None,
    )
    .await;
    assert!(texture_exists(&state, owners.of_admin.spare.id).await);

    let (status, deleted) = call(
        &app,
        &owners.operator,
        "DELETE",
        &format!(
            "/api/v1/admin/texture-library/textures/{}",
            owners.of_user.spare.id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{deleted}");
    assert!(!texture_exists(&state, owners.of_user.spare.id).await);
}
