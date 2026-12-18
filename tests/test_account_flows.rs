//! Account flows through Forge: registration answers for taken names and addresses, the
//! last-administrator rule of the administration, and the administrator listing's email-standing
//! filter (the other flows are in `account_flows/`). Run on SQLite by default and on PostgreSQL
//! and MySQL with `ASTER_TEST_DATABASE_BACKEND`.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

mod account_flows;

use actix_web::test;
use serde_json::{Value, json};

use account_flows::{PASSWORD, login, mailed_link, post, register, set_config, setup_site};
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

/// One `GET /api/v1/admin/users` as the bearer `caller`, with `query` appended.
async fn list_users<S, B>(app: &S, caller: &str, query: &str) -> (u16, Value)
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let uri = if query.is_empty() {
        "/api/v1/admin/users".to_owned()
    } else {
        format!("/api/v1/admin/users?{query}")
    };
    let req = crate::common::request::get()
        .uri(&uri)
        .insert_header(crate::common::bearer_header(caller))
        .to_request();
    let resp = test::call_service(app, req).await;
    let status = resp.status().as_u16();
    (status, test::read_body_json(resp).await)
}

/// The `username` values of a listing answer, sorted.
fn usernames(body: &Value) -> Vec<String> {
    let mut names: Vec<String> = body["data"]["items"]
        .as_array()
        .expect("user items")
        .iter()
        .map(|user| user["username"].as_str().expect("username").to_owned())
        .collect();
    names.sort_unstable();
    names
}

#[actix_web::test]
async fn the_user_list_filters_accounts_by_email_standing() {
    let (state, mailbox) = setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(&app);
    set_config(
        &app,
        &admin,
        "auth_register_activation_enabled",
        json!("true"),
    )
    .await;

    // A proven address: registered and activated.
    let answer = register(&app, "proven_user", "proven@example.org").await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let token = mailed_link(
        &state,
        &mailbox,
        "proven@example.org",
        "/app/activate#token=",
    )
    .await;
    let activated = post(
        &app,
        "/api/v1/auth/register/activate",
        None,
        json!({ "token": token, "password": PASSWORD }),
    )
    .await;
    assert_eq!(activated.status, 200, "{}", activated.body);

    // An address still awaiting its activation.
    let answer = register(&app, "awaiting_user", "awaiting@example.org").await;
    assert_eq!(answer.status, 200, "{}", answer.body);

    // An administrator-created account: its address is assumed.
    let created = post(
        &app,
        "/api/v1/admin/users",
        Some(&admin),
        json!({
            "username": "created_user",
            "email": "created@example.org",
            "password": "tgbynujmki77"
        }),
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.body);

    // Every account shows with its standing when unfiltered.
    let (status, body) = list_users(&app, &admin, "").await;
    assert_eq!(status, 200, "{}", body);
    let items = body["data"]["items"].as_array().expect("user items");
    let standing_of = |username: &str| -> String {
        items
            .iter()
            .find(|user| user["username"] == username)
            .map(|user| {
                user["email_standing"]
                    .as_str()
                    .expect("standing")
                    .to_owned()
            })
            .unwrap_or_else(|| panic!("{username} is missing from the listing"))
    };
    assert_eq!(standing_of("admin"), "assumed");
    assert_eq!(standing_of("proven_user"), "proven");
    assert_eq!(standing_of("awaiting_user"), "awaiting_activation");
    assert_eq!(standing_of("created_user"), "assumed");

    for (query, mut expected) in [
        ("standing=proven", vec!["proven_user"]),
        ("standing=awaiting_activation", vec!["awaiting_user"]),
        ("standing=assumed", vec!["admin", "created_user"]),
        // No account of this instance has an unchecked address; the filter still answers.
        ("standing=unchecked", vec![]),
    ] {
        let (status, body) = list_users(&app, &admin, query).await;
        assert_eq!(status, 200, "{query}: {}", body);
        expected.sort_unstable();
        assert_eq!(usernames(&body), expected, "filtering by {query}");
        assert_eq!(
            body["data"]["total"].as_u64(),
            Some(expected.len() as u64),
            "the total counts the filtered page only ({query})",
        );
    }

    // The standing filter combines with the role filter.
    let (status, body) = list_users(&app, &admin, "standing=assumed&role=admin").await;
    assert_eq!(status, 200, "{}", body);
    assert_eq!(usernames(&body), vec!["admin".to_owned()]);
}

#[actix_web::test]
async fn the_user_list_refuses_an_unknown_standing_and_hides_from_users() {
    let (state, _mailbox) = setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(&app);

    let (status, body) = list_users(&app, &admin, "standing=verified").await;
    assert_eq!(status, 400, "{}", body);

    // An ordinary account is refused the listing, standing filter or not.
    let created = post(
        &app,
        "/api/v1/admin/users",
        Some(&admin),
        json!({
            "username": "plain_user",
            "email": "plain@example.org",
            "password": "tgbynujmki77"
        }),
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.body);
    let signed_in = login(&app, "plain_user", "tgbynujmki77").await;
    let access = signed_in
        .access
        .as_ref()
        .expect("an administrator-created account signs in");
    let req = crate::common::request::get()
        .uri("/api/v1/admin/users?standing=proven")
        .insert_header(crate::common::bearer_header(access))
        .to_request();
    // The admin middleware answers the refusal as an error, not a response.
    let refusal = match test::try_call_service(&app, req).await {
        Ok(response) => panic!(
            "a plain account is refused the listing, got {}",
            response.status()
        ),
        Err(error) => error,
    };
    assert_eq!(
        refusal.error_response().status(),
        actix_web::http::StatusCode::FORBIDDEN
    );
}
