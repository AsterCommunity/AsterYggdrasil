//! Account flows through Forge: registration answers for taken names and addresses, and the
//! last-administrator rule of the administration (the other flows are in `account_flows/`). Run on
//! SQLite by default and on PostgreSQL and MySQL with `ASTER_TEST_DATABASE_BACKEND`.

#[macro_use]
mod common;

mod account_flows;

use actix_web::test;
use serde_json::{Value, json};

use aster_forge_auth::sessions::Actor;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::ops::audit::AuditRequestInfo;
use aster_yggdrasil::services::user::admin::{
    self, AdminCreateUserInput, AdminUpdateUserInput, AdminUserInfo,
};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};

fn info() -> AuditRequestInfo {
    AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    }
}

async fn register_status<S, B>(app: &S, username: &str, email: &str) -> (u16, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let req = crate::common::request::post()
        .uri("/api/v1/auth/register")
        .peer_addr("127.0.0.1:12345".parse().unwrap())
        .set_json(json!({
            "username": username,
            "email": email,
            "password": "password1234",
        }))
        .to_request();
    let resp = test::call_service(app, req).await;
    let status = resp.status().as_u16();
    (status, test::read_body_json(resp).await)
}

#[actix_web::test]
async fn registration_without_activation_answers_taken_names_and_addresses() {
    let state = common::setup().await;
    let app = create_test_app!(state);
    setup_admin!(app);

    let (status, _) = register_status(&app, "BobBuilder", "bob@example.org").await;
    assert_eq!(status, 200, "the first registration of a name signs in");

    let (status, body) = register_status(&app, "BobBuilder", "other@example.org").await;
    assert_eq!(status, 400, "the same name again: {body}");
    assert_eq!(body["code"], "auth.username_exists");
    assert_ne!(
        body["error"]["retryable"],
        json!(true),
        "a taken name is not retryable"
    );

    let (status, body) = register_status(&app, "bobbuilder", "third@example.org").await;
    assert_eq!(status, 400, "a case-only variant is the same name: {body}");
    assert_eq!(body["code"], "auth.username_exists");

    let (status, body) = register_status(&app, "carol_crafts", "bob@example.org").await;
    assert_eq!(status, 400, "another account's address: {body}");
    assert_eq!(body["code"], "auth.email_exists");
}

async fn create(state: &AppState, username: &str, role: UserRole) -> AdminUserInfo {
    admin::create_user(
        state,
        Actor::Offline,
        AdminCreateUserInput {
            username: username.to_owned(),
            email: format!("{username}@example.org"),
            password: Some("password1234".to_owned()),
            role,
            operator_scopes: None,
            status: UserStatus::Active,
            must_change_password: None,
        },
        &info(),
    )
    .await
    .expect("account created")
    .user
}

async fn update(
    state: &AppState,
    id: i64,
    input: AdminUpdateUserInput,
) -> aster_yggdrasil::errors::Result<AdminUserInfo> {
    admin::update_user(state, Actor::Offline, id, input, &info()).await
}

fn disable() -> AdminUpdateUserInput {
    AdminUpdateUserInput {
        status: Some(UserStatus::Disabled),
        ..AdminUpdateUserInput::default()
    }
}

fn demote() -> AdminUpdateUserInput {
    AdminUpdateUserInput {
        role: Some(UserRole::User),
        ..AdminUpdateUserInput::default()
    }
}

#[actix_web::test]
async fn administrators_manage_each_other_but_never_the_last_one() {
    let state = common::setup().await;
    let first = create(&state, "first_admin", UserRole::Admin).await;
    let second = create(&state, "second_admin", UserRole::Admin).await;
    let third = create(&state, "third_admin", UserRole::Admin).await;

    // Any administrator may be disabled, demoted or deleted while another one stays active.
    let disabled = update(&state, first.id, disable())
        .await
        .expect("first disabled");
    assert_eq!(disabled.status, UserStatus::Disabled);
    let demoted = update(&state, second.id, demote())
        .await
        .expect("second demoted");
    assert_eq!(demoted.role, UserRole::User);

    // The third is the last active administrator now: all three are refused, nothing written.
    let refused = update(&state, third.id, disable()).await.unwrap_err();
    assert_eq!(refused.api_error_code().as_str(), "forbidden");
    let refused = update(&state, third.id, demote()).await.unwrap_err();
    assert_eq!(refused.api_error_code().as_str(), "forbidden");
    let refused = admin::delete_user(&state, Actor::Offline, third.id, &info())
        .await
        .unwrap_err();
    assert_eq!(refused.api_error_code().as_str(), "forbidden");
    let kept = admin::get_user(&state, third.id)
        .await
        .expect("third still there");
    assert_eq!(kept.role, UserRole::Admin);
    assert_eq!(kept.status, UserStatus::Active);

    // With another active administrator again, the third may go.
    update(
        &state,
        first.id,
        AdminUpdateUserInput {
            status: Some(UserStatus::Active),
            ..AdminUpdateUserInput::default()
        },
    )
    .await
    .expect("first enabled again");
    admin::delete_user(&state, Actor::Offline, third.id, &info())
        .await
        .expect("third deleted while first is active");
    assert!(admin::get_user(&state, third.id).await.is_err());
}
