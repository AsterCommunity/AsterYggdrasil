//! Integration tests for the admin audit log CSV export.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use actix_web::body::{BodySize, MessageBody as _};
use actix_web::test;
use aster_yggdrasil::config::branding::BRANDING_TITLE;

const EXPORT: &str = "/api/v1/admin/audit-logs/export";
const AUDIT_SCOPE: &str = "com.astercosm.yggdrasil.permission.admin.audit";
const USERS_SCOPE: &str = "com.astercosm.yggdrasil.permission.admin.users";

#[actix_web::test]
async fn admin_exports_the_filtered_audit_log_as_a_csv_stream() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    let req = crate::common::request::put()
        .uri(&format!("/api/v1/admin/config/{}", BRANDING_TITLE.key()))
        .insert_header(common::bearer_header(&token))
        .set_json(serde_json::json!({ "value": "Export Test Title" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let req = crate::common::request::get()
        .uri(&format!("{EXPORT}?action=config_update"))
        .insert_header(common::bearer_header(&token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers().get("content-type").unwrap(),
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        resp.headers().get("content-disposition").unwrap(),
        "attachment; filename=\"asteryggdrasil-audit.csv\""
    );
    assert_eq!(
        resp.response().body().size(),
        BodySize::Stream,
        "the export streams instead of buffering the file"
    );
    let body = String::from_utf8(test::read_body(resp).await.to_vec()).unwrap();
    let lines: Vec<&str> = body.split_terminator("\r\n").collect();
    assert_eq!(
        lines[0],
        "id,created_at,actor_user_id,actor_username,action,entity_type,entity_id,entity_name,\
         details,ip_address,user_agent,truncated"
    );
    assert_eq!(lines.len(), 2, "only the config update matches: {lines:?}");
    let row = lines[1];
    assert!(
        row.contains(",admin,config_update,system_config,"),
        "the row names its actor: {row}"
    );
    assert!(
        row.contains(&format!(",{},", BRANDING_TITLE.key())),
        "the row names the config key: {row}"
    );
}

/// Creates a user through the admin API, with `extra` merged into the request.
async fn create_user<S, B, E>(app: &S, admin_token: &str, username: &str, extra: serde_json::Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: actix_web::body::MessageBody,
    E: std::fmt::Debug,
{
    let mut payload = serde_json::json!({
        "username": username,
        "email": format!("{username}@example.com"),
        "password": "password1234",
    });
    payload
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let req = crate::common::request::post()
        .uri("/api/v1/admin/users")
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(payload)
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status(), 201, "creating {username}");
}

#[actix_web::test]
async fn the_export_needs_the_audit_scope() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(app);
    create_user(
        &app,
        &admin_token,
        "audit-operator",
        serde_json::json!({ "role": "operator", "operator_scopes": [AUDIT_SCOPE] }),
    )
    .await;
    create_user(
        &app,
        &admin_token,
        "users-operator",
        serde_json::json!({ "role": "operator", "operator_scopes": [USERS_SCOPE] }),
    )
    .await;
    create_user(&app, &admin_token, "plain-user", serde_json::json!({})).await;

    let req = crate::common::request::get().uri(EXPORT).to_request();
    assert_service_status!(app, req, 401);

    for (username, status) in [
        ("plain-user", 403),
        ("users-operator", 403),
        ("audit-operator", 200),
    ] {
        let token = login_user!(app, username, "password1234");
        let req = crate::common::request::get()
            .uri(EXPORT)
            .insert_header(common::bearer_header(&token))
            .to_request();
        assert_service_status!(app, req, status);
    }
}
