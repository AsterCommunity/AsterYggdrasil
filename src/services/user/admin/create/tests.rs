use actix_web::HttpMessage as _;
use aster_forge_auth::sessions::{Actor, SessionProof};
use aster_forge_utils::net::{OriginFields, Scheme, TrustedProxies};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};

use super::{AdminCreateUserInput, create_user};
use crate::runtime::AccountRuntimeState as _;
use crate::runtime::AppState;
use crate::runtime::test_support::{self, TEST_ACCOUNT_PASSWORD};
use crate::services::auth::local::{PasswordSignIn, current_user, sign_in_with_password};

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
async fn a_disabled_creation_cannot_sign_in_and_keeps_its_name_and_address() {
    let state = test_support::setup_state().await;
    test_support::create_account(
        &state,
        "support_op",
        "support_op@example.test",
        UserRole::Operator,
    )
    .await;
    let proof = proof_for(&state, "support_op").await;
    let mut input = AdminCreateUserInput {
        username: "locked_out".to_string(),
        email: "locked_out@example.test".to_string(),
        password: Some(TEST_ACCOUNT_PASSWORD.to_string()),
        role: UserRole::User,
        operator_scopes: None,
        status: UserStatus::Disabled,
        must_change_password: None,
    };
    let created = create_user(&state, Actor::Session(&proof), input.clone(), &info())
        .await
        .expect("disabled account created");
    assert_eq!(created.user.status, UserStatus::Disabled);
    let request = test_support::client_request();
    let refused = sign_in_with_password(
        &state,
        "locked_out",
        TEST_ACCOUNT_PASSWORD,
        test_support::source_checked(&state, &request),
        &request,
    )
    .await;
    assert!(
        matches!(refused, Err(ref error) if error.api_error_code().as_str() == "auth.credentials_failed"),
        "a disabled account cannot sign in: {refused:?}"
    );
    input.username = "locked_out".to_string();
    input.email = "other@example.test".to_string();
    let taken_name = create_user(&state, Actor::Session(&proof), input.clone(), &info())
        .await
        .expect_err("username taken");
    assert_eq!(taken_name.api_error_code().as_str(), "auth.username_exists");
    input.username = "other_locked".to_string();
    input.email = "locked_out@example.test".to_string();
    let taken_email = create_user(&state, Actor::Session(&proof), input, &info())
        .await
        .expect_err("email taken");
    assert_eq!(taken_email.api_error_code().as_str(), "auth.email_exists");
}
