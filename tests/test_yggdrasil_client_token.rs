//! The launcher `clientToken` is stored sealed (#244): the database holds an envelope bound to
//! the session, never the plaintext, while the protocol behavior is unchanged — `authenticate`
//! echoes the token, `refresh` requires and echoes it, a mismatching token is refused, and a
//! token generated for a request that omits one behaves the same.

#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index JSON bodies of known shapes."
)]

#[macro_use]
mod common;

use actix_web::test;
use aster_forge_crypto::SecretEnvelope;
use aster_yggdrasil_migration::secrets::SealedSecretSubject;
use common::accounts::launcher_session_extras;
use serde_json::Value;

/// The stored form of the launcher session `access_token`'s client token: its envelope and the
/// plaintext it opens to with the test master key.
macro_rules! stored_client_token {
    ($state:expr, $access:expr) => {{
        let extras = launcher_session_extras(&$state, $access).await;
        let envelope = SecretEnvelope::parse(&extras.client_token)
            .expect("the stored client token is a sealed envelope");
        let opened = common::secret_keys()
            .open(
                &SealedSecretSubject::ClientToken {
                    session_id: extras.session_id.clone(),
                },
                envelope.as_str(),
            )
            .expect("the stored envelope opens with the test master key");
        (envelope.as_str().to_owned(), opened)
    }};
}

/// `authenticate` for the seeded admin; returns the access token and the echoed client token.
macro_rules! authenticate {
    ($app:expr, $client_token:expr) => {{
        let mut body = serde_json::json!({
            "username": "admin@example.com",
            "password": "password1234",
            "agent": { "name": "Minecraft", "version": 1 }
        });
        if let Some(client_token) = $client_token {
            body["clientToken"] = serde_json::Value::String(client_token.to_owned());
        }
        let req = common::request::post()
            .uri("/api/yggdrasil/authserver/authenticate")
            .set_json(body)
            .to_request();
        let resp = test::call_service(&$app, req).await;
        assert_eq!(resp.status(), 200);
        let body: Value = test::read_body_json(resp).await;
        (
            body["accessToken"].as_str().unwrap().to_string(),
            body["clientToken"].as_str().unwrap().to_string(),
        )
    }};
}

/// `refresh` with `access` and `client_token` (`None` sends none); returns the status, and
/// asserts a successful answer echoes the original plaintext.
macro_rules! refresh_status {
    ($app:expr, $access:expr, $client_token:expr) => {{
        let mut body = serde_json::json!({ "accessToken": $access });
        if let Some(client_token) = $client_token {
            body["clientToken"] = serde_json::Value::String(client_token.to_owned());
        }
        let req = common::request::post()
            .uri("/api/yggdrasil/authserver/refresh")
            .set_json(body)
            .to_request();
        let resp = test::call_service(&$app, req).await;
        let status = resp.status().as_u16();
        if status == 200 {
            let body: Value = test::read_body_json(resp).await;
            assert_eq!(
                body["clientToken"].as_str().unwrap(),
                $client_token.expect("an echoed refresh sends the client token"),
                "refresh echoes the original plaintext"
            );
        }
        status
    }};
}

#[actix_web::test]
async fn client_token_is_stored_sealed_and_the_protocol_is_unchanged() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);

    let plaintext = "launcher-client";
    let (mut access, echoed) = authenticate!(app, Some(plaintext));
    assert_eq!(echoed, plaintext);

    let (envelope, opened) = stored_client_token!(state, &access);
    assert_ne!(envelope, plaintext, "no plaintext client token at rest");
    assert_eq!(opened, plaintext);

    // A refresh under the original token renews and echoes; a mismatching token is refused.
    assert_eq!(refresh_status!(app, &access, Some(plaintext)), 200);
    let (rotated_access, echoed) = authenticate!(app, Some(plaintext));
    assert_eq!(echoed, plaintext);
    assert_eq!(
        refresh_status!(app, &rotated_access, Some("another-client")),
        403
    );
    assert_eq!(refresh_status!(app, &rotated_access, Some(plaintext)), 200);

    // The live session's stored value stays sealed and opens to the original.
    let (envelope, opened) = stored_client_token!(state, &rotated_access);
    assert_ne!(envelope, plaintext);
    assert_eq!(opened, plaintext);
    access = rotated_access;

    let req = common::request::post()
        .uri("/api/yggdrasil/authserver/invalidate")
        .set_json(serde_json::json!({ "accessToken": access }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn a_generated_client_token_is_sealed_and_echoed() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    setup_admin!(app);

    let (access, generated) = authenticate!(app, None::<&str>);
    assert!(!generated.is_empty());

    let (envelope, opened) = stored_client_token!(state, &access);
    assert_ne!(envelope, generated, "no plaintext client token at rest");
    assert_eq!(opened, generated);

    assert_eq!(refresh_status!(app, &access, Some(&generated)), 200);
}
