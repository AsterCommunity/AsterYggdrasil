//! 集成测试：`user_invitations`。

#[macro_use]
mod common;

use crate::common::clock::wall_now;
use actix_web::test;
use aster_yggdrasil::config::{auth_runtime, local_email_policy, site_url};
use aster_yggdrasil::entities::user_invitation;
use aster_yggdrasil::types::audit::{AuditAction, AuditEntityType};
use aster_yggdrasil::types::mail::MailTemplate;
use aster_yggdrasil::types::user::UserInvitationStatus;
use chrono::{DateTime, Duration, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder, Set,
};
use serde_json::Value;

macro_rules! create_invitation {
    ($app:expr, $admin_token:expr, $email:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/admin/users/invitations")
            .insert_header(("Cookie", common::access_cookie_header(&$admin_token)))
            .insert_header(common::csrf_header_for(&$admin_token))
            .set_json(serde_json::json!({ "email": $email }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 201, "create invitation should return 201");
        let body: Value = test::read_body_json(resp).await;
        body["data"].clone()
    }};
}

macro_rules! create_invitation_with_status {
    ($app:expr, $admin_token:expr, $email:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/admin/users/invitations")
            .insert_header(("Cookie", common::access_cookie_header(&$admin_token)))
            .insert_header(common::csrf_header_for(&$admin_token))
            .set_json(serde_json::json!({ "email": $email }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        let status = resp.status();
        let body: Value = test::read_body_json(resp).await;
        (status, body)
    }};
}

macro_rules! accept_invitation_with_status {
    ($app:expr, $token:expr, $username:expr, $password:expr) => {{
        let req = test::TestRequest::post()
            .uri(&format!(
                "/api/v1/auth/invitations/{}/accept",
                urlencoding::encode($token)
            ))
            .set_json(serde_json::json!({
                "username": $username,
                "password": $password
            }))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        let status = resp.status();
        let body: Value = test::read_body_json(resp).await;
        (status, body)
    }};
}

macro_rules! list_invitations {
    ($app:expr, $admin_token:expr) => {{
        let req = test::TestRequest::get()
            .uri("/api/v1/admin/users/invitations?limit=20")
            .insert_header(("Cookie", common::access_cookie_header(&$admin_token)))
            .insert_header(common::csrf_header_for(&$admin_token))
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200, "list invitations should return 200");
        let body: Value = test::read_body_json(resp).await;
        body["data"].clone()
    }};
}

fn extract_invitation_token(invitation: &Value) -> String {
    let url = invitation["invitation_url"]
        .as_str()
        .expect("create response should include invitation_url");
    let (_, token) = url
        .rsplit_once("/invite/")
        .expect("invitation URL should contain /invite/");
    token.to_string()
}

async fn latest_invitation_row(
    db: &sea_orm::DatabaseConnection,
    email: &str,
) -> user_invitation::Model {
    user_invitation::Entity::find()
        .filter(user_invitation::Column::Email.eq(email))
        .order_by_desc(user_invitation::Column::Id)
        .one(db)
        .await
        .expect("invitation lookup should succeed")
        .expect("invitation row should exist")
}

async fn count_invitations_by_status(
    db: &sea_orm::DatabaseConnection,
    email: &str,
    status: UserInvitationStatus,
) -> u64 {
    use sea_orm::PaginatorTrait;

    user_invitation::Entity::find()
        .filter(user_invitation::Column::Email.eq(email))
        .filter(user_invitation::Column::Status.eq(status))
        .count(db)
        .await
        .expect("invitation count should succeed")
}

/// The newest queued invitation mail, in whatever state dispatch left it.
async fn latest_invitation_outbox(
    outbox: &aster_forge_mail::MailOutboxStore,
) -> QueuedInvitationMail {
    let entry = outbox
        .find_latest(&[MailTemplate::UserInvitation.code()])
        .await
        .expect("mail outbox lookup should succeed")
        .expect("user invitation outbox row should exist");
    QueuedInvitationMail {
        to_address: entry.to_address,
        template_code: entry.template_code.as_str().to_owned(),
        payload_json: entry.payload_json.into(),
    }
}

/// The fields of a queued invitation mail the tests check.
struct QueuedInvitationMail {
    to_address: String,
    template_code: String,
    payload_json: String,
}

async fn expire_invitation(db: &sea_orm::DatabaseConnection, id: i64) {
    let mut active = user_invitation::Entity::find_by_id(id)
        .one(db)
        .await
        .expect("invitation lookup should succeed")
        .expect("invitation row should exist")
        .into_active_model();
    active.expires_at = Set(wall_now() - Duration::minutes(1));
    active
        .update(db)
        .await
        .expect("invitation expiry update should succeed");
}

#[actix_web::test]
async fn test_invitation_lifecycle_accepts_and_marks_user_email_verified() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let outbox_store = state.forge_stores.mail_outbox.clone();
    let mail_sender = state.mail_sender.clone();
    let drain_state = state.clone();
    state.runtime_config.apply(common::system_config_model(
        site_url::PUBLIC_SITE_URL_KEY,
        r#"["https://drive.example.test"]"#,
    ));
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let invitation = create_invitation!(app, admin_token, " Invited@Example.COM ");
    assert_eq!(invitation["email"], "invited@example.com");
    assert_eq!(invitation["status"], "pending");
    assert_eq!(invitation["mail_queued"], true);
    let invitation_url = invitation["invitation_url"].as_str().unwrap();
    assert!(invitation_url.starts_with("https://drive.example.test/app/invite/"));
    let token = extract_invitation_token(&invitation);

    let list = list_invitations!(app, admin_token);
    let listed = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == invitation["id"].as_i64())
        .expect("new pending invitation should be listed");
    assert!(listed.get("invitation_url").is_none());

    let outbox = latest_invitation_outbox(&outbox_store).await;
    assert_eq!(outbox.to_address, "invited@example.com");
    assert_eq!(outbox.template_code, MailTemplate::UserInvitation.as_str());
    assert!(
        outbox.payload_json.contains(&token),
        "stored payload should contain the plaintext token only for mail delivery"
    );
    let pending_row = latest_invitation_row(&db, "invited@example.com").await;
    assert_ne!(pending_row.token_hash, token);

    common::flush_mail_outbox(&drain_state).await;
    let memory_sender = aster_forge_mail::memory_sender_ref(&mail_sender)
        .expect("memory mail sender should be available in tests");
    let message = memory_sender
        .last_message()
        .expect("invitation email should be sent");
    assert_eq!(message.to.address, "invited@example.com");
    assert!(message.text_body.contains(invitation_url));

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/invitations/{}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["email"], "invited@example.com");

    let (status, body) = accept_invitation_with_status!(app, &token, "invited_user", "password123");
    assert_eq!(status, 201);
    assert_eq!(body["data"]["username"], "invited_user");
    assert_eq!(body["data"]["email"], "invited@example.com");
    assert_eq!(body["data"]["email_verified"], true);

    let row = latest_invitation_row(&db, "invited@example.com").await;
    assert_eq!(row.status, UserInvitationStatus::Accepted);
    assert_eq!(row.accepted_user_id, body["data"]["id"].as_i64());
    assert!(row.accepted_at.is_some());
    assert!(
        row.token_hash.len() == 64 && row.token_hash != token,
        "database should still keep the SHA-256 hash for token lookup"
    );

    let (status, body) =
        accept_invitation_with_status!(app, &token, "invited_user_2", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.invitation_accepted");
}

#[actix_web::test]
async fn test_invitation_uses_configured_ttl_for_expiry_and_mail_text() {
    let state = common::setup().await;
    let outbox_store = state.forge_stores.mail_outbox.clone();
    state.runtime_config.apply(common::system_config_model(
        auth_runtime::AUTH_USER_INVITATION_TTL_SECS_KEY,
        "3600",
    ));
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let invitation = create_invitation!(app, admin_token, "ttl@example.com");
    let created_at = DateTime::parse_from_rfc3339(invitation["created_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&Utc);
    let expires_at = DateTime::parse_from_rfc3339(invitation["expires_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(expires_at - created_at, Duration::seconds(3600));

    let outbox = latest_invitation_outbox(&outbox_store).await;
    let payload: Value =
        serde_json::from_str(&outbox.payload_json).expect("payload should be JSON");
    assert_eq!(payload["expires_in"], "1 hour");
}

#[actix_web::test]
async fn test_duplicate_invitation_revokes_previous_pending_and_only_new_token_works() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let req = test::TestRequest::post()
        .uri("/api/v1/admin/users/invitations")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({ "email": "Duplicate@Example.COM" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201, "create invitation should return 201");
    let body: Value = test::read_body_json(resp).await;
    let first = body["data"].clone();
    let first_id = first["id"].as_i64().unwrap();
    let first_token = extract_invitation_token(&first);

    let req = test::TestRequest::post()
        .uri("/api/v1/admin/users/invitations")
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .set_json(serde_json::json!({ "email": "duplicate@example.com" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201, "create invitation should return 201");
    let body: Value = test::read_body_json(resp).await;
    let second = body["data"].clone();
    let second_id = second["id"].as_i64().unwrap();
    let second_token = extract_invitation_token(&second);
    assert_ne!(first_id, second_id);
    assert_ne!(first_token, second_token);
    assert_eq!(first["email"], "duplicate@example.com");
    assert_eq!(second["email"], "duplicate@example.com");

    assert_eq!(
        count_invitations_by_status(&db, "duplicate@example.com", UserInvitationStatus::Revoked)
            .await,
        1
    );
    assert_eq!(
        count_invitations_by_status(&db, "duplicate@example.com", UserInvitationStatus::Pending)
            .await,
        1
    );

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/invitations/{}",
            urlencoding::encode(&first_token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.invitation_revoked");

    let (status, body) =
        accept_invitation_with_status!(app, &second_token, "duplicate_user", "password123");
    assert_eq!(status, 201);
    assert_eq!(body["data"]["email"], "duplicate@example.com");
}

#[actix_web::test]
async fn test_invitation_revoke_blocks_accept_and_rejects_non_pending_revoke() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let invitation = create_invitation!(app, admin_token, "revoked@example.com");
    let invitation_id = invitation["id"].as_i64().unwrap();
    let token = extract_invitation_token(&invitation);

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/admin/users/invitations/{invitation_id}/revoke"
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["status"], "revoked");
    assert!(body["data"]["revoked_at"].is_string());
    assert!(body["data"].get("invitation_url").is_none());

    let (status, body) = accept_invitation_with_status!(app, &token, "revoked_user", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.invitation_revoked");

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/admin/users/invitations/{invitation_id}/revoke"
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.invitation_revoked");
}

#[actix_web::test]
async fn test_invitation_create_and_revoke_audit_invitation_entity() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);

    let invitation = create_invitation!(app, admin_token, "audit-invite@example.com");
    let invitation_id = invitation["id"].as_i64().unwrap();

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/admin/users/invitations/{invitation_id}/revoke"
        ))
        .insert_header(("Cookie", common::access_cookie_header(&admin_token)))
        .insert_header(common::csrf_header_for(&admin_token))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");
    }
    let mut entries: Vec<_> = common::audit_entries(&state)
        .await
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.action,
                AuditAction::AdminCreateInvitation | AuditAction::AdminRevokeInvitation
            )
        })
        .collect();
    entries.sort_by_key(|entry| entry.id);

    let create = entries
        .iter()
        .find(|entry| entry.action == AuditAction::AdminCreateInvitation)
        .expect("create invitation audit should be recorded");
    assert_eq!(create.entity_type, AuditEntityType::Invitation);
    assert_eq!(create.entity_id, Some(invitation_id));
    assert_eq!(
        create.entity_name.as_deref(),
        Some("audit-invite@example.com")
    );

    let revoke = entries
        .iter()
        .find(|entry| entry.action == AuditAction::AdminRevokeInvitation)
        .expect("revoke invitation audit should be recorded");
    assert_eq!(revoke.entity_type, AuditEntityType::Invitation);
    assert_eq!(revoke.entity_id, Some(invitation_id));
    assert_eq!(
        revoke.entity_name.as_deref(),
        Some("audit-invite@example.com")
    );
}

#[actix_web::test]
async fn test_invitation_expiry_is_refreshed_by_verify_list_and_accept() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);

    let invitation = create_invitation!(app, admin_token, "expired@example.com");
    let invitation_id = invitation["id"].as_i64().unwrap();
    let token = extract_invitation_token(&invitation);
    expire_invitation(&db, invitation_id).await;

    let list = list_invitations!(app, admin_token);
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(invitation_id))
        .expect("expired invitation should be listed");
    assert_eq!(item["status"], "expired");
    assert!(item.get("invitation_url").is_none());

    let row = latest_invitation_row(&db, "expired@example.com").await;
    assert_eq!(row.status, UserInvitationStatus::Pending);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/auth/invitations/{}",
            urlencoding::encode(&token)
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.invitation_expired");

    let list = list_invitations!(app, admin_token);
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(invitation_id))
        .expect("expired invitation should be listed");
    assert_eq!(item["status"], "expired");
    assert!(item.get("invitation_url").is_none());

    let row = latest_invitation_row(&db, "expired@example.com").await;
    assert_eq!(row.status, UserInvitationStatus::Expired);

    let (status, body) = accept_invitation_with_status!(app, &token, "expired_user", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.invitation_expired");
}

#[actix_web::test]
async fn test_invitation_accept_rejects_conflicts_invalid_token_and_bad_credentials() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);
    admin_create_user!(
        app,
        admin_token,
        "existinguser",
        "existing@example.com",
        "password123"
    );

    let (status, body) = create_invitation_with_status!(app, admin_token, "existing@example.com");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.email_exists");

    let invitation = create_invitation!(app, admin_token, "conflict@example.com");
    let token = extract_invitation_token(&invitation);

    let (status, body) = accept_invitation_with_status!(app, &token, "existinguser", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.username_exists");

    let (status, body) = accept_invitation_with_status!(app, &token, "ab", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "bad_request");

    let (status, body) = accept_invitation_with_status!(app, &token, "bad.name", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("username may only contain letters, numbers, underscores and hyphens")
    );

    let (status, body) =
        accept_invitation_with_status!(app, &token, "a2345678901234567", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("username must be 4-16 characters")
    );

    let (status, body) = accept_invitation_with_status!(app, &token, "valid_new_user", "short");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "bad_request");

    let (status, body) =
        accept_invitation_with_status!(app, &token, "valid_new_user", &"a".repeat(129));
    assert_eq!(status, 400);
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["msg"]
            .as_str()
            .unwrap_or_default()
            .contains("password must be 8-128 characters")
    );

    let (status, body) =
        accept_invitation_with_status!(app, "not-a-real-token", "valid_new_user", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.invitation_invalid");
}

#[actix_web::test]
async fn test_invitations_require_admin_but_accept_when_public_registration_disabled() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);
    state.runtime_config.apply(common::system_config_model(
        auth_runtime::AUTH_ALLOW_USER_REGISTRATION_KEY,
        "false",
    ));
    admin_create_user!(
        app,
        admin_token,
        "plainuser",
        "plain@example.com",
        "password123"
    );
    let plain_token = login_user!(app, "plainuser", "password123");

    let req = test::TestRequest::post()
        .uri("/api/v1/admin/users/invitations")
        .insert_header(("Cookie", common::access_cookie_header(&plain_token)))
        .insert_header(common::csrf_header_for(&plain_token))
        .set_json(serde_json::json!({ "email": "blocked-admin@example.com" }))
        .to_request();
    let err = test::try_call_service(&app, req).await.unwrap_err();
    assert_eq!(err.error_response().status(), 403);

    let invitation = create_invitation!(app, admin_token, "closed-registration@example.com");
    let token = extract_invitation_token(&invitation);

    let req = test::TestRequest::post()
        .uri("/api/v1/auth/register")
        .set_json(serde_json::json!({
            "username": "public_closed",
            "email": "public-closed@example.com",
            "password": "password123"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 403);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.registration_disabled");

    let (status, body) =
        accept_invitation_with_status!(app, &token, "closedreguser", "password123");
    assert_eq!(status, 201);
    assert_eq!(body["data"]["email"], "closed-registration@example.com");
}

#[actix_web::test]
async fn test_invitation_accept_respects_captcha_policy() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);
    state.runtime_config.apply(common::system_config_model(
        auth_runtime::AUTH_CAPTCHA_ENABLED_KEY,
        "true",
    ));

    let invitation = create_invitation!(app, admin_token, "captcha-invite@example.com");
    let token = extract_invitation_token(&invitation);

    let (status, body) =
        accept_invitation_with_status!(app, &token, "captcha_invited", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.captcha_required");
    let row = latest_invitation_row(&db, "captcha-invite@example.com").await;
    assert_eq!(row.status, UserInvitationStatus::Pending);
    assert!(row.accepted_user_id.is_none());

    state.runtime_config.apply(common::system_config_model(
        auth_runtime::AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED_KEY,
        "false",
    ));
    let invitation = create_invitation!(app, admin_token, "captcha-switch@example.com");
    let token = extract_invitation_token(&invitation);

    let (status, body) =
        accept_invitation_with_status!(app, &token, "captcha_switch", "password123");
    assert_eq!(status, 201);
    assert_eq!(body["data"]["email"], "captcha-switch@example.com");
}

#[actix_web::test]
async fn test_invitation_respects_local_email_policy_on_create_and_accept() {
    let state = common::setup().await;
    let db = state.writer_db().clone();
    let app = create_test_app!(state.clone());
    let (admin_token, _) = register_and_login!(app);

    state.runtime_config.apply(common::system_config_model(
        local_email_policy::AUTH_LOCAL_EMAIL_ALLOWLIST_KEY,
        r#"["allowed.test"]"#,
    ));

    let (status, body) = create_invitation_with_status!(app, admin_token, "blocked@example.com");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.email_not_allowlisted");

    let invitation = create_invitation!(app, admin_token, "policy@allowed.test");
    let token = extract_invitation_token(&invitation);

    state.runtime_config.apply(common::system_config_model(
        local_email_policy::AUTH_LOCAL_EMAIL_BLOCKLIST_KEY,
        r#"["policy@allowed.test"]"#,
    ));

    let (status, body) = accept_invitation_with_status!(app, &token, "policy_user", "password123");
    assert_eq!(status, 400);
    assert_eq!(body["code"], "auth.email_blocked");

    let row = latest_invitation_row(&db, "policy@allowed.test").await;
    assert_eq!(row.status, UserInvitationStatus::Pending);
    assert!(row.accepted_user_id.is_none());
}

/// Expiry follows the injected clock: the same invitation verifies at creation
/// and is expired once the clock passes its TTL, with no sleeping and no
/// rewritten row.
#[actix_web::test]
async fn test_invitation_expiry_follows_the_injected_clock() {
    let clock = aster_forge_utils::time::ManualClock::new(wall_now());
    let state = common::rebuild_state(&common::setup().await, |parts| {
        parts.clock = aster_forge_db::clock::Clock::new(std::sync::Arc::new(clock.clone()));
    });
    let app = create_test_app!(state);
    let (admin_token, _) = register_and_login!(app);
    let invitation = create_invitation!(app, admin_token, "clock@example.com");
    let token = extract_invitation_token(&invitation);
    let verify = || {
        test::TestRequest::get()
            .uri(&format!(
                "/api/v1/auth/invitations/{}",
                urlencoding::encode(&token)
            ))
            .to_request()
    };

    assert_eq!(test::call_service(&app, verify()).await.status(), 200);

    let expires_at: DateTime<Utc> = invitation["expires_at"].as_str().unwrap().parse().unwrap();
    clock.set(expires_at + Duration::seconds(1));
    let resp = test::call_service(&app, verify()).await;
    assert_eq!(resp.status(), 400);
    let body: Value = test::read_body_json(resp).await;
    assert_eq!(body["code"], "auth.invitation_expired");
}

/// A pending invitation for `token`, issued by a fresh admin: the race tests accept it through
/// the service, so they need the raw token, which the API only puts into the mail.
async fn insert_pending_invitation(
    state: &aster_yggdrasil::runtime::AppState,
    token: &str,
    email: &str,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
) -> i64 {
    let inviter = aster_yggdrasil::db::repository::user_repo::create(
        state.writer_db(),
        created_at,
        "race_inviter",
        "race-inviter@example.com",
        "hash",
        aster_yggdrasil::types::user::UserRole::Admin,
    )
    .await
    .expect("the inviter should be created");
    user_invitation::ActiveModel {
        email: Set(email.to_owned()),
        token_hash: Set(aster_forge_crypto::sha256_hex(token.as_bytes())),
        status: Set(UserInvitationStatus::Pending),
        invited_by: Set(inviter.id),
        accepted_user_id: Set(None),
        expires_at: Set(expires_at),
        created_at: Set(created_at),
        updated_at: Set(created_at),
        accepted_at: Set(None),
        revoked_at: Set(None),
        ..Default::default()
    }
    .insert(state.writer_db())
    .await
    .expect("the invitation should be inserted")
    .id
}

/// A connection of its own, to watch the lock-wait view while both instance pools are busy.
async fn lock_observer(state: &aster_yggdrasil::runtime::AppState) -> sea_orm::DatabaseConnection {
    aster_yggdrasil::db::open_database(
        &state.config.database_config().expect("database config"),
        &aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .expect("the observer should connect")
    .writer()
    .clone()
}

/// Two acceptances of one invitation race (`PostgreSQL`, `MySQL`): the first holds the
/// invitation row lock, the second is seen waiting for it, and once the first commits the
/// second decides on the accepted row and is refused. Exactly one account is created. `SQLite`
/// serializes the two write transactions at `BEGIN IMMEDIATE`, so there is no wait to observe.
#[actix_web::test]
async fn concurrent_acceptances_of_one_invitation_admit_exactly_one() {
    use aster_forge_db::interleave::Scenario;
    use aster_forge_db::lock_wait::{Session, wait_for_lock_waiter};
    use aster_yggdrasil::api::error_code::AsterErrorCode;
    use aster_yggdrasil::services::user::invitation::accept_invitation;

    let (state, peer, _guard) = common::setup_instance_pair().await;
    let Some(session) = Session::of(peer.writer_db())
        .await
        .expect("the peer session should be read")
    else {
        return;
    };
    let now = wall_now();
    let invitation_id = insert_pending_invitation(
        &state,
        "race-token",
        "race-invitee@example.com",
        now,
        now + Duration::hours(1),
    )
    .await;

    let scenario = Scenario::new();
    let after_lock = scenario
        .arm("user_invitation_accept.after_lock")
        .expect("the pause point arms");
    let first_state = state.clone();
    let first = scenario.spawn("first", async move {
        accept_invitation(&first_state, "race-token", "first_invitee", "password123").await
    });
    let first_paused = after_lock
        .reached()
        .await
        .expect("the first acceptance holds the invitation lock");
    let mut second = tokio::spawn(async move {
        accept_invitation(&peer, "race-token", "second_invitee", "password123").await
    });
    let observer = lock_observer(&state).await;
    wait_for_lock_waiter(
        &observer,
        &[session],
        &mut second,
        "the second acceptance waits for the invitation lock",
    )
    .await;
    first_paused.release();

    let accepted = first
        .join()
        .await
        .expect("the first acceptance finishes")
        .expect("the first acceptance creates the account");
    let error = second
        .await
        .expect("the second acceptance finishes")
        .expect_err("the second acceptance is refused");
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::AuthInvitationAccepted
    );

    let row = user_invitation::Entity::find_by_id(invitation_id)
        .one(state.writer_db())
        .await
        .expect("invitation lookup should succeed")
        .expect("invitation row should exist");
    assert_eq!(row.status, UserInvitationStatus::Accepted);
    assert_eq!(row.accepted_user_id, Some(accepted.id));
    assert!(
        aster_yggdrasil::db::repository::user_repo::find_by_username(
            state.writer_db(),
            "second_invitee"
        )
        .await
        .expect("user lookup should succeed")
        .is_none(),
        "the refused acceptance creates no account"
    );
    observer.close().await.expect("the observer closes");
}

/// An invitation that expires while an acceptance waits for its row lock is refused
/// (`PostgreSQL`, `MySQL`): another transaction holds the invitation `FOR UPDATE`; the
/// acceptance's clock reads before the expiry while the lock is held and after it once released
/// (`LockAwareClock`), so the acceptance must read it after the lock and refuse.
#[actix_web::test]
async fn an_invitation_expiring_while_the_acceptance_waits_is_refused() {
    use aster_forge_db::clock::LockAwareClock;
    use aster_forge_db::lock::LockingSelect as _;
    use aster_forge_db::lock_wait::{Session, wait_for_lock_waiter};
    use aster_yggdrasil::api::error_code::AsterErrorCode;
    use aster_yggdrasil::services::user::invitation::accept_invitation;

    let (state, peer, _guard) = common::setup_instance_pair().await;
    let Some(session) = Session::of(peer.writer_db())
        .await
        .expect("the peer session should be read")
    else {
        return;
    };
    let t0 = wall_now().timestamp();
    let at = |seconds: i64| DateTime::<Utc>::from_timestamp(seconds, 0).expect("a valid timestamp");
    insert_pending_invitation(
        &state,
        "expiring-token",
        "expiring-invitee@example.com",
        at(t0),
        at(t0 + 60),
    )
    .await;
    let clock = std::sync::Arc::new(LockAwareClock::new(t0 + 30, t0 + 120));
    let waiter = common::rebuild_state(&peer, |parts| {
        parts.clock = aster_forge_db::clock::Clock::new(clock.clone());
    });

    let holding = aster_forge_db::transaction::begin(state.writer_db())
        .await
        .expect("the holder begins");
    let locked = user_invitation::Entity::find()
        .filter(user_invitation::Column::Email.eq("expiring-invitee@example.com"))
        .one_for_update(&holding)
        .await
        .expect("the holder locks the invitation");
    assert!(locked.into_option().is_some(), "the invitation is locked");
    let mut accepting = tokio::spawn(async move {
        accept_invitation(&waiter, "expiring-token", "late_invitee", "password123").await
    });
    let observer = lock_observer(&state).await;
    wait_for_lock_waiter(
        &observer,
        &[session],
        &mut accepting,
        "the acceptance waits for the invitation lock",
    )
    .await;
    clock.release();
    aster_forge_db::transaction::commit(holding)
        .await
        .expect("the holder releases the invitation");

    let error = accepting
        .await
        .expect("the acceptance finishes")
        .expect_err("an invitation expired after the wait is refused");
    assert_eq!(
        error.api_error_code(),
        AsterErrorCode::AuthInvitationExpired
    );
    assert_eq!(
        clock.reads_while_held(),
        0,
        "the acceptance reads the clock only after the invitation lock"
    );
    assert!(
        aster_yggdrasil::db::repository::user_repo::find_by_username(
            state.writer_db(),
            "late_invitee"
        )
        .await
        .expect("user lookup should succeed")
        .is_none(),
        "the refused acceptance creates no account"
    );
    observer.close().await.expect("the observer closes");
}
