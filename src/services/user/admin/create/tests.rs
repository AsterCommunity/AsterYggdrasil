use actix_web::HttpMessage as _;
use aster_forge_auth::sessions::{Actor, SessionProof};
use aster_forge_utils::net::{OriginFields, Scheme, TrustedProxies};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};

use super::{
    AdminCreateUserInput, AdminUpdateUserInput, create_user, disable_created_user, update_user,
};
use crate::runtime::AccountRuntimeState as _;
use crate::runtime::AppState;
use crate::runtime::test_support::{self, TEST_ACCOUNT_PASSWORD};
use crate::services::auth::local::{PasswordSignIn, current_user, sign_in_with_password};
use crate::services::user::admin::get_user;

fn info() -> crate::services::ops::audit::AuditRequestInfo {
    crate::services::ops::audit::AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    }
}

async fn proof_for(state: &AppState, username: &str) -> SessionProof {
    let request = test_support::client_request();
    let signed = sign_in_with_password(
        state,
        username,
        TEST_ACCOUNT_PASSWORD,
        test_support::source_checked(state, &request),
        &request,
    )
    .await
    .expect("sign-in");
    let PasswordSignIn::SignedIn(session) = signed else {
        panic!("no backoff expected");
    };
    let headers = aster_forge_middleware::browser::BrowserHeaders::from_actix(&request).unwrap();
    let transport = state
        .accounts()
        .browser(state.runtime_config())
        .transport(&headers.request());
    let mut cookie_pairs = Vec::new();
    for header in transport.response_headers(session.cookies()) {
        if header.0 == "Set-Cookie"
            && let Some(pair) = header.1.split(';').next()
        {
            cookie_pairs.push(pair.to_string());
        }
    }
    let cookie = cookie_pairs.join("; ");
    let request = actix_web::test::TestRequest::default()
        .insert_header(("Cookie", cookie))
        .to_http_request();
    let peer = std::net::IpAddr::from([198, 51, 100, 7]);
    let trusted = TrustedProxies::default();
    request
        .extensions_mut()
        .insert(trusted.client_address(peer, []));
    request.extensions_mut().insert(trusted.request_origin(
        peer,
        OriginFields {
            scheme: Scheme::Http,
            host: Some("panel.test"),
            forwarded_proto: None,
            forwarded_host: None,
        },
    ));
    current_user(state, &request)
        .await
        .expect("current user")
        .proof()
        .expect("unrestricted session")
}

#[tokio::test]
async fn disabled_creation_by_an_operator_creates_a_disabled_account() {
    let state = test_support::setup_state().await;
    test_support::create_account(
        &state,
        "support_op",
        "support_op@example.test",
        UserRole::Operator,
    )
    .await;
    let proof = proof_for(&state, "support_op").await;
    let created = create_user(
        &state,
        Actor::Session(&proof),
        AdminCreateUserInput {
            username: "new_disabled".to_string(),
            email: "new_disabled@example.test".to_string(),
            password: Some(TEST_ACCOUNT_PASSWORD.to_string()),
            role: UserRole::User,
            operator_scopes: None,
            status: UserStatus::Disabled,
            must_change_password: None,
        },
        &info(),
    )
    .await
    .expect("disabled account created");
    assert_eq!(created.user.status, UserStatus::Disabled);
}

#[tokio::test]
async fn a_disabled_creation_rolls_back_when_disable_is_refused_after_promotion() {
    let state = test_support::setup_state().await;
    test_support::create_account(
        &state,
        "support_op",
        "support_op@example.test",
        UserRole::Operator,
    )
    .await;
    let proof = proof_for(&state, "support_op").await;
    test_support::create_account(
        &state,
        "existing_admin",
        "existing_admin@example.test",
        UserRole::Admin,
    )
    .await;
    let created =
        test_support::create_account(&state, "promoted", "promoted@example.test", UserRole::User)
            .await;
    update_user(
        &state,
        Actor::Offline,
        created.id(),
        AdminUpdateUserInput {
            role: Some(UserRole::Admin),
            ..AdminUpdateUserInput::default()
        },
        &info(),
    )
    .await
    .expect("promoted by an administrator");

    let error = disable_created_user(&state, Actor::Session(&proof), created.id(), &info())
        .await
        .expect_err("operator may not disable a promoted administrator");
    assert_eq!(error.api_error_code().as_str(), "forbidden");
    assert!(
        get_user(&state, created.id()).await.is_err(),
        "the new account is deleted, not left active"
    );
}
