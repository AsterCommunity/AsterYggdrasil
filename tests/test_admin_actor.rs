//! Who may administer whom, through the admin routes: an operator with the users permission
//! manages ordinary users only (never an administrator, another operator or itself, never a role
//! or a permission, and it creates ordinary users only), has no settings access, and
//! administrators manage each other.

#[macro_use]
mod common;

use actix_web::http::StatusCode;
use serde_json::{Value, json};

use common::request::answer;

const USERS: &str = "com.astercosm.yggdrasil.permission.admin.users";
const SETTINGS: &str = "com.astercosm.yggdrasil.permission.admin.settings";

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
