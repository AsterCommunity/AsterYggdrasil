//! Integration tests for the admin audit log CSV export
//! (`GET /api/v1/admin/audit-logs/export`).

#[macro_use]
mod common;

use crate::common::clock::wall_now;
use actix_web::body::MessageBody;
use actix_web::http::header;
use actix_web::test;
use aster_yggdrasil::db::repository::user_repo;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::ops::audit::{AuditAction, AuditEntityType};

const HEADER: &str = "id,created_at,actor_user_id,actor_username,action,entity_type,entity_id,\
                      entity_name,details,ip_address,user_agent";

/// Creates an operator holding `scopes` through the admin API.
async fn create_operator<S, B, E>(app: &S, admin_token: &str, username: &str, scopes: &[&str])
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = E,
        >,
    B: MessageBody,
    E: std::fmt::Debug,
{
    let req = test::TestRequest::post()
        .uri("/api/v1/admin/users")
        .insert_header(("Cookie", common::access_cookie_header(admin_token)))
        .insert_header(common::csrf_header_for(admin_token))
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(serde_json::json!({
            "username": username,
            "email": format!("{username}@example.com"),
            "password": "password1234",
            "role": "operator",
            "operator_scopes": scopes,
        }))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(
        resp.status(),
        201,
        "admin create operator should return 201"
    );
}

/// The data lines of an export body, after checking the byte order mark and
/// the header line.
fn data_lines(body: &[u8]) -> Vec<String> {
    let text = std::str::from_utf8(body).expect("the export is UTF-8");
    let text = text
        .strip_prefix('\u{feff}')
        .expect("the export starts with a UTF-8 byte order mark");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some(HEADER));
    lines.map(str::to_owned).collect()
}

/// Stores one audit entry directly, as an audited write would.
async fn insert_entry(
    state: &AppState,
    user_id: i64,
    action: AuditAction,
    entity_type: AuditEntityType,
    entity_name: &str,
) {
    let store = &state.forge_stores.audit_logs;
    let request = aster_forge_audit::AuditLogCreate {
        idempotency_key: aster_forge_utils::idempotency_key::IdempotencyKey::parse(&format!(
            "test:{}",
            uuid::Uuid::new_v4()
        ))
        .unwrap(),
        user_id,
        action: action.as_str().to_string(),
        entity_type: entity_type.as_str().to_string(),
        entity_id: Some(7),
        entity_name: Some(entity_name.to_string()),
        details: Some(serde_json::json!({ "source": "export-test", "n": 1 }).to_string()),
        ip_address: Some("203.0.113.7".to_string()),
        user_agent: Some("export-test".to_string()),
        created_at: wall_now(),
    };
    let created = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        store.create_in(txn, request).await
    })
    .await
    .expect("test audit entry should insert");
    assert!(
        matches!(
            created,
            aster_forge_audit::AuditLogCreateOutcome::Created(_)
        ),
        "each test entry has a fresh key"
    );
}

fn header_value<'a>(headers: &'a actix_web::http::header::HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .unwrap_or_else(|| panic!("{name} header missing"))
        .to_str()
        .unwrap()
}

fn export_request(uri: &str, token: &str) -> actix_http::Request {
    test::TestRequest::get()
        .uri(uri)
        .insert_header(common::bearer_header(token))
        .to_request()
}

#[actix_web::test]
async fn export_requires_the_audit_permission() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let admin_token = setup_admin!(app);
    let user_token = register_user!(
        app,
        "export-user",
        "export-user@example.com",
        "password1234"
    );
    create_operator(
        &app,
        &admin_token,
        "users-operator",
        &["com.astercosm.yggdrasil.permission.admin.users"],
    )
    .await;
    create_operator(
        &app,
        &admin_token,
        "audit-operator",
        &["com.astercosm.yggdrasil.permission.admin.audit"],
    )
    .await;
    let users_operator = login_user!(app, "users-operator", "password1234");
    let audit_operator = login_user!(app, "audit-operator", "password1234");
    let uri = "/api/v1/admin/audit-logs/export";

    let req = test::TestRequest::get().uri(uri).to_request();
    assert_service_status!(app, req, 401);
    assert_service_status!(app, export_request(uri, &user_token), 403);
    assert_service_status!(
        app,
        export_request(uri, &users_operator),
        403,
        "an operator without the audit scope must not export"
    );
    let resp = test::call_service(&app, export_request(uri, &audit_operator)).await;
    assert_eq!(resp.status(), 200, "the audit scope grants the export");
}

#[actix_web::test]
async fn export_streams_the_filtered_entries_as_csv() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let token = setup_admin!(app);
    let admin_id = user_repo::find_by_username(state.reader_db(), "admin")
        .await
        .unwrap()
        .expect("admin exists")
        .id;
    insert_entry(
        &state,
        admin_id,
        AuditAction::MinecraftTextureUpload,
        AuditEntityType::MinecraftTexture,
        "=SUM(1,2)",
    )
    .await;
    insert_entry(
        &state,
        0,
        AuditAction::MinecraftTextureUpload,
        AuditEntityType::MinecraftProfile,
        "other target",
    )
    .await;

    let resp = test::call_service(
        &app,
        export_request("/api/v1/admin/audit-logs/export", &token),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let headers = resp.headers();
    assert_eq!(
        header_value(headers, header::CONTENT_TYPE.as_str()),
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        header_value(headers, header::CACHE_CONTROL.as_str()),
        "no-store"
    );
    let disposition = header_value(headers, header::CONTENT_DISPOSITION.as_str());
    assert!(
        disposition.starts_with("attachment; filename=\"asteryggdrasil-audit-")
            && disposition.ends_with(".csv\""),
        "{disposition}"
    );
    let total: usize = header_value(headers, "X-Audit-Export-Rows")
        .parse()
        .unwrap();
    let all = data_lines(&test::read_body(resp).await);
    assert_eq!(all.len(), total);
    assert!(total >= 3, "setup and both inserted entries are exported");

    // The listing's filters apply; the actor's username is resolved.
    let resp = test::call_service(
        &app,
        export_request(
            "/api/v1/admin/audit-logs/export?action=minecraft_texture_upload&entity_type=minecraft_texture",
            &token,
        ),
    )
    .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(header_value(resp.headers(), "X-Audit-Export-Rows"), "1");
    let rows = data_lines(&test::read_body(resp).await);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert!(
        row.contains(&format!(
            ",{admin_id},admin,minecraft_texture_upload,minecraft_texture,7,"
        )),
        "{row}"
    );
    // A formula in a stored value is neutralized and quoted, not exported live.
    assert!(row.contains(",\"'=SUM(1,2)\","), "{row}");
    assert!(row.contains("export-test"), "{row}");
    assert!(row.ends_with(",203.0.113.7,export-test"), "{row}");

    let resp = test::call_service(
        &app,
        export_request(
            "/api/v1/admin/audit-logs/export?action=no_such_action",
            &token,
        ),
    )
    .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(header_value(resp.headers(), "X-Audit-Export-Rows"), "0");
    assert!(data_lines(&test::read_body(resp).await).is_empty());
}

/// A malformed `after`/`before` is refused with 400 instead of being dropped,
/// which would silently widen the export (and the listings) to every entry;
/// a well-formed bound still narrows the selection.
#[actix_web::test]
async fn malformed_time_bounds_are_refused_not_ignored() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let token = setup_admin!(app);

    for uri in [
        "/api/v1/admin/audit-logs/export?after=not-a-date",
        "/api/v1/admin/audit-logs/export?before=2026-99-99T00:00:00Z",
        "/api/v1/admin/audit-logs?after=2026-06-06",
        "/api/v1/account/audit-logs?before=yesterday",
    ] {
        let resp = test::call_service(&app, export_request(uri, &token)).await;
        assert_eq!(resp.status(), 400, "{uri}");
        let body: serde_json::Value = test::read_body_json(resp).await;
        assert_eq!(body["code"], "request.malformed", "{uri}");
    }

    let resp = test::call_service(
        &app,
        export_request(
            "/api/v1/admin/audit-logs/export?after=2999-01-01T00:00:00Z",
            &token,
        ),
    )
    .await;
    assert_eq!(resp.status(), 200);
    assert_eq!(header_value(resp.headers(), "X-Audit-Export-Rows"), "0");
    assert!(data_lines(&test::read_body(resp).await).is_empty());
}
