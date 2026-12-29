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

use account_flows::{
    Answer, PASSWORD, admin_view, call, login, mailed_link, post, register, set_config, setup_site,
};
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
    assert_eq!(
        refused.api_error_code().as_str(),
        "user.last_admin_protected"
    );
    let refused = update(&state, third.id, demote()).await.unwrap_err();
    assert_eq!(
        refused.api_error_code().as_str(),
        "user.last_admin_protected"
    );
    let refused = admin::delete_user(&state, Actor::Offline, third.id, &info())
        .await
        .unwrap_err();
    assert_eq!(
        refused.api_error_code().as_str(),
        "user.last_admin_protected"
    );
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

/// One `PATCH /api/v1/admin/users/{id}` as the bearer `admin`.
async fn patch_user<S, B>(app: &S, admin: &str, id: i64, body: Value) -> Answer
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        crate::common::request::patch()
            .uri(&format!("/api/v1/admin/users/{id}"))
            .insert_header(crate::common::bearer_header(admin))
            .set_json(body)
            .to_request(),
    )
    .await
}

/// One `GET /api/v1/admin/audit-logs` as the bearer `admin`.
async fn audit_log_entries<S, B>(app: &S, admin: &str, action: &str) -> Vec<Value>
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    let uri = format!("/api/v1/admin/audit-logs?action={action}&limit=50");
    let req = crate::common::request::get()
        .uri(&uri)
        .insert_header(crate::common::bearer_header(admin))
        .to_request();
    let resp = test::call_service(app, req).await;
    assert_eq!(resp.status().as_u16(), 200, "audit listing");
    let body: Value = test::read_body_json(resp).await;
    body["data"]["items"]
        .as_array()
        .expect("audit items")
        .clone()
}

#[actix_web::test]
async fn an_administrator_proves_and_unproves_the_address() {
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

    // An account an administrator created: its address is assumed, and it may sign in.
    let created = post(
        &app,
        "/api/v1/admin/users",
        Some(&admin),
        json!({
            "username": "standing_user",
            "email": "standing@example.org",
            "password": "tgbynujmki77"
        }),
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.body);
    let user_id = created.body["data"]["user"]["id"]
        .as_i64()
        .expect("user id");
    let standing_user = login(&app, "standing_user", "tgbynujmki77").await;
    assert_eq!(standing_user.status, 200, "{}", standing_user.body);
    let access = standing_user
        .access
        .as_ref()
        .expect("the assumed account signs in")
        .clone();

    // A registration still awaiting its activation mail cannot sign in (an opaque refusal, like
    // any standing that may not sign in).
    let answer = register(&app, "awaiting_user", "awaiting@example.org").await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let awaiting = login(&app, "awaiting_user", PASSWORD).await;
    assert_eq!(awaiting.status, 401, "{}", awaiting.body);
    assert_eq!(awaiting.code(), "auth.credentials_failed");

    // Prove moves the awaiting account out of its wait: it may sign in now.
    let awaiting_id = admin_view(&app, &admin, "awaiting_user")
        .await
        .expect("the awaiting account")["id"]
        .as_i64()
        .expect("awaiting id");
    let proved = patch_user(
        &app,
        &admin,
        awaiting_id,
        json!({ "email_standing": "prove" }),
    )
    .await;
    assert_eq!(proved.status, 200, "{}", proved.body);
    assert_eq!(proved.body["data"]["email_standing"], "proven");
    assert!(proved.body["data"]["email_verified_at"].is_string());
    let let_in = login(&app, "awaiting_user", PASSWORD).await;
    assert_eq!(
        let_in.status, 200,
        "proven lets the account in: {}",
        let_in.body
    );

    // Proving the assumed account changes nothing else: no session ends, and proving again is
    // nothing to do.
    let proved = patch_user(&app, &admin, user_id, json!({ "email_standing": "prove" })).await;
    assert_eq!(proved.status, 200, "{}", proved.body);
    assert_eq!(proved.body["data"]["email_standing"], "proven");
    let still_in = send_me(&app, &access).await;
    assert_eq!(still_in, 200, "a prove ends no session");

    // Unprove withdraws the proof: the standing falls back to unchecked, the verification time
    // is cleared, and the sessions of the account end.
    let unproved = patch_user(
        &app,
        &admin,
        user_id,
        json!({ "email_standing": "unprove" }),
    )
    .await;
    assert_eq!(unproved.status, 200, "{}", unproved.body);
    assert_eq!(unproved.body["data"]["email_standing"], "unchecked");
    assert!(unproved.body["data"]["email_verified_at"].is_null());
    let kicked = send_me(&app, &access).await;
    assert_eq!(kicked, 401, "the withdrawal ends every session");

    // The unchecked standing keeps sign-in open (locking the account out is a disable).
    let back_in = login(&app, "standing_user", "tgbynujmki77").await;
    assert_eq!(back_in.status, 200, "{}", back_in.body);

    // The reset of the unproven address goes through the owner's re-verification path: the
    // credentials without a sign-in go first, and the mail that carries the link proves the
    // address again.
    let asked = post(
        &app,
        "/api/v1/auth/password/reset/request",
        None,
        json!({ "email": "standing@example.org" }),
    )
    .await;
    assert_eq!(asked.status, 200, "{}", asked.body);
    let token = mailed_link(
        &state,
        &mailbox,
        "standing@example.org",
        "/app/reset-password#token=",
    )
    .await;
    let preview = call(
        &app,
        crate::common::request::get()
            .uri(&format!(
                "/api/v1/auth/password/reset/preview?token={}",
                urlencoding::encode(&token)
            ))
            .to_request(),
    )
    .await;
    assert_eq!(preview.status, 200, "{}", preview.body);
    assert_eq!(
        preview.body["data"], "removes_credentials",
        "the unproven reset warns about the removed credentials",
    );
    let confirmed = post(
        &app,
        "/api/v1/auth/password/reset/confirm",
        None,
        json!({ "token": token, "new_password": "fresh-password-9012" }),
    )
    .await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    let view = admin_view(&app, &admin, "standing_user")
        .await
        .expect("the account is there");
    assert_eq!(view["email_standing"], "proven", "the reset mail re-proves");
    assert_eq!(
        login(&app, "standing_user", "fresh-password-9012")
            .await
            .status,
        409,
        "the new password works, restricted to the access review",
    );

    // The standing and the address (or the activation) are decided in separate requests.
    let conflict = patch_user(
        &app,
        &admin,
        user_id,
        json!({ "email_standing": "prove", "email": "moved@example.org" }),
    )
    .await;
    assert_eq!(conflict.status, 400, "{}", conflict.body);
    assert_eq!(conflict.code(), "user.email_standing_conflict");
    let conflict = patch_user(
        &app,
        &admin,
        user_id,
        json!({ "email_standing": "unprove", "activate": true }),
    )
    .await;
    assert_eq!(conflict.status, 400, "{}", conflict.body);
    assert_eq!(conflict.code(), "user.email_standing_conflict");

    // Both channels audited the changes: Forge's administration through the product's audit
    // presentation. The prove that found the account so already wrote nothing, so it audited
    // nothing.
    assert_eq!(
        audit_log_entries(&app, &admin, "admin_prove_email")
            .await
            .len(),
        2
    );
    assert_eq!(
        audit_log_entries(&app, &admin, "admin_unprove_email")
            .await
            .len(),
        1
    );
}

/// `GET /api/v1/auth/me` with the bearer `access`, reduced to its status.
async fn send_me<S, B>(app: &S, access: &str) -> u16
where
    S: actix_web::dev::Service<
            actix_http::Request,
            Response = actix_web::dev::ServiceResponse<B>,
            Error = actix_web::Error,
        >,
    B: actix_web::body::MessageBody,
{
    call(
        app,
        crate::common::request::get()
            .uri("/api/v1/auth/me")
            .insert_header(crate::common::bearer_header(access))
            .to_request(),
    )
    .await
    .status
}

#[actix_web::test]
async fn the_initial_administrators_proof_is_never_withdrawn() {
    let (state, _mailbox) = setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(&app);

    // The initial administrator (the instance's recovery anchor) may be proven.
    let proved = patch_user(&app, &admin, 1, json!({ "email_standing": "prove" })).await;
    assert_eq!(proved.status, 200, "{}", proved.body);
    assert_eq!(proved.body["data"]["email_standing"], "proven");

    // The withdrawal is refused with its stable code, and the proof stays.
    let refused = patch_user(&app, &admin, 1, json!({ "email_standing": "unprove" })).await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert_eq!(
        refused.code(),
        "auth.initial_admin_email_standing_blocked",
        "{}",
        refused.body
    );
    let view = admin_view(&app, &admin, "admin").await.expect("the admin");
    assert_eq!(view["email_standing"], "proven");

    // The guard answers a plain administrator the same way.
    let created = post(
        &app,
        "/api/v1/admin/users",
        Some(&admin),
        json!({
            "username": "second_admin",
            "email": "second@example.org",
            "password": "tgbynujmki77",
            "role": "admin"
        }),
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.body);
    let second = login(&app, "second_admin", "tgbynujmki77").await;
    let access = second.access.expect("the new administrator signs in");
    let refused = call(
        &app,
        crate::common::request::default()
            .method(actix_web::http::Method::PATCH)
            .uri("/api/v1/admin/users/1")
            .peer_addr("127.0.0.1:12345".parse().unwrap())
            .insert_header(crate::common::bearer_header(&access))
            .set_json(json!({ "email_standing": "unprove" }))
            .to_request(),
    )
    .await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert_eq!(refused.code(), "auth.initial_admin_email_standing_blocked");
}

#[actix_web::test]
async fn an_operator_is_refused_the_standing_override_of_staff() {
    let (state, _mailbox) = setup_site().await;
    let app = create_test_app!(state.clone());
    let admin = setup_admin!(&app);

    // An operator with the users permission manages ordinary users only.
    let created = post(
        &app,
        "/api/v1/admin/users",
        Some(&admin),
        json!({
            "username": "ops_user",
            "email": "ops@example.org",
            "password": "tgbynujmki77",
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.permission.admin.users"]
        }),
    )
    .await;
    assert_eq!(created.status, 201, "{}", created.body);
    let signed_in = login(&app, "ops_user", "tgbynujmki77").await;
    let access = signed_in.access.expect("the operator signs in");

    // The standing override of an administrator is refused, prove or unprove.
    for action in ["prove", "unprove"] {
        let refused = call(
            &app,
            crate::common::request::default()
                .method(actix_web::http::Method::PATCH)
                .uri("/api/v1/admin/users/1")
                .peer_addr("127.0.0.1:12345".parse().unwrap())
                .insert_header(crate::common::bearer_header(&access))
                .set_json(json!({ "email_standing": action }))
                .to_request(),
        )
        .await;
        assert_eq!(refused.status, 403, "{action}: {}", refused.body);
        assert_eq!(refused.code(), "user.management_forbidden", "{action}");
    }
    let view = admin_view(&app, &admin, "admin").await.expect("the admin");
    assert_eq!(view["email_standing"], "assumed", "nothing was written",);
}
