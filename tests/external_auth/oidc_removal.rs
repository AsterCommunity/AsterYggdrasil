//! Provider deletion and unlinking: authorization, session lifetime, atomicity and audit.
#![expect(
    clippy::indexing_slicing,
    reason = "Test assertions index known fixture rows and JSON bodies."
)]

use actix_web::test;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::external::store::{IdentityId, Unlink};
use aster_forge_auth::sessions::{Recency, Revocation, SessionLock, SessionProof};
use aster_forge_db::testing::interleave::{InterleaveError, Scenario};
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil::api::error_code::AsterErrorCode;
use aster_yggdrasil::db::repository::external_auth_provider_repo;
use aster_yggdrasil::runtime::{AccountRuntimeState as _, AppState};
use aster_yggdrasil::services::auth::external;
use aster_yggdrasil::services::ops::audit::{AuditAction, AuditRequestInfo};
use aster_yggdrasil::types::user::UserRole;
use serde_json::Value;

use super::{sign_in, vouching};
use crate::common;
use crate::external_auth::flow;
use crate::external_auth::oidc::{
    configure_oidc_public_site_url, create_external_auth_provider_with,
    create_external_auth_provider_with_key, created_provider_key, external_auth_provider_model,
    start_mock_external_auth_provider,
};

async fn session_proof(state: &AppState, access: &str) -> SessionProof {
    let live = state
        .accounts()
        .sessions()
        .live(access)
        .await
        .expect("session lookup")
        .expect("live session");
    SessionProof::new(&live).expect("unrestricted session")
}

#[actix_web::test]
async fn deleting_a_provider_removes_only_its_identities_and_audits_the_admin_once() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let (state, clock) = common::setup_with_manual_clock().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let actor = session_proof(&state, &admin).await.account();
    let created = create_external_auth_provider_with(&app, &admin, vouching(&mock.issuer)).await;
    let key = created_provider_key(&created);
    let id = created["data"]["id"].as_i64().expect("provider id");
    let uri = format!("/api/v1/admin/external-auth/providers/{id}");
    let mut other = vouching(&mock.issuer);
    other.display_name_prefix = "other".to_string();
    let kept = create_external_auth_provider_with_key(&app, &admin, other).await;

    let mut identities = Vec::new();
    for (index, provider) in [&key, &key, &kept].into_iter().enumerate() {
        mock.set_subject(&format!("subject-{index}"));
        mock.set_email(&format!("linked{index}@example.com"));
        let (_, access) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, provider).await);
        let set = flow::set_first_password(&app, &access, "oidc-first-zvpueqes").await;
        assert_eq!(set.status(), 200);
        let access = common::extract_cookie(&set, "ygg-access").expect("a new session");
        let account = session_proof(&state, &access).await.account();
        let links = flow::links(&app, &access).await;
        assert_eq!(links.len(), 1);
        assert_eq!(links[0]["provider_key"], *provider);
        let identity = IdentityId::new(links[0]["id"].as_i64().expect("identity id"));
        identities.push((account, identity, access));
    }
    let delete = || common::request::delete().uri(&uri);
    let (status, _) = common::request::answer(&app, delete().to_request()).await;
    assert_eq!(status, 401);
    let req = delete()
        .insert_header(common::bearer_header(&identities[0].2))
        .to_request();
    let (status, body) = common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], AsterErrorCode::AuthAdminRequired.as_str());
    assert!(
        common::audit_entries(&state, AuditAction::AdminDeleteExternalAuthProvider)
            .await
            .is_empty()
    );

    // Deletion requires a live session, not the recent sign-in needed to add a credential.
    clock.advance(chrono::TimeDelta::seconds(601));
    let as_admin = || {
        delete()
            .insert_header(("Cookie", common::access_cookie_header(&admin)))
            .insert_header(common::csrf_header_for(&admin))
            .to_request()
    };
    let (status, body) = common::request::answer(&app, as_admin()).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["code"], AsterErrorCode::Success.as_str());
    let missing = external_auth_provider_repo::find_by_id(state.writer_db(), id)
        .await
        .expect_err("the row is gone");
    assert_eq!(missing.api_error_code(), AsterErrorCode::NotFound);
    // The links route hides orphaned rows. Ask Forge directly whether each identity survived.
    for (index, (account, identity, _)) in identities.into_iter().enumerate() {
        let surviving = state
            .accounts()
            .external_identities()
            .find_for_account(account, identity)
            .await
            .expect("identity lookup");
        assert_eq!(surviving.is_some(), index == 2, "identity {index}");
    }
    let (status, body) = common::request::answer(&app, as_admin()).await;
    assert_eq!(status, 404);
    assert_eq!(
        body["code"],
        AsterErrorCode::ExternalAuthProviderNotFound.as_str()
    );
    let entries = common::audit_entries(&state, AuditAction::AdminDeleteExternalAuthProvider).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].user_id, actor.get());
    assert_eq!(entries[0].entity_id, Some(id));
    assert_eq!(entries[0].entity_name.as_deref(), Some(key.as_str()));
    let details: Value =
        serde_json::from_str(entries[0].details.as_deref().expect("provider details"))
            .expect("audit JSON");
    assert_eq!(details["key"], key);
    assert_eq!(details["kind"], "oidc");
    assert!(details.get("client_secret").is_none());
    assert!(
        common::audit_entries(&state, AuditAction::UserExternalAuthUnlink)
            .await
            .is_empty()
    );
    server.stop(true).await;
}

#[actix_web::test]
async fn provider_deletion_rechecks_the_admin_role_after_authentication() {
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let second = common::accounts::create_account(
        &state,
        "otheradmin",
        "otheradmin@example.test",
        UserRole::Admin,
    )
    .await;
    let access = login_user!(
        app,
        second.username(),
        common::accounts::TEST_ACCOUNT_PASSWORD
    );
    let proof = session_proof(&state, &access).await;
    let provider = crate::external_auth::insert_provider(
        &state,
        external_auth_provider_model("unchanged", "https://issuer.example.test", false),
        None,
    )
    .await;
    let req = common::request::patch()
        .uri(&format!("/api/v1/admin/users/{}", second.id()))
        .insert_header(common::bearer_header(&admin))
        .set_json(serde_json::json!({
            "role": "operator",
            "operator_scopes": ["com.astercosm.yggdrasil.permission.admin.users"]
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 200);
    assert_eq!(
        session_proof(&state, &access).await,
        proof,
        "only the role changed"
    );
    let req = common::request::delete()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{}",
            provider.id
        ))
        .insert_header(common::bearer_header(&access))
        .to_request();
    let (status, body) = common::request::answer(&app, req).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], AsterErrorCode::AuthAdminRequired.as_str());
    // A request that already passed the route guard must still make the same decision.
    for id in [provider.id, i64::MAX] {
        let error = external::delete_provider(&state, &proof, id)
            .await
            .expect_err("lost administrator role");
        assert_eq!(error.api_error_code(), AsterErrorCode::AuthAdminRequired);
    }
    assert_eq!(
        external_auth_provider_repo::find_by_id(state.writer_db(), provider.id)
            .await
            .expect("provider retained")
            .key,
        provider.key
    );
    assert!(
        common::audit_entries(&state, AuditAction::AdminDeleteExternalAuthProvider)
            .await
            .is_empty()
    );
}

#[actix_web::test]
async fn a_revoked_session_cannot_delete_a_provider_or_unlink_an_identity() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    let (_, owner) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    let set = flow::set_first_password(&app, &owner, "oidc-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let owner = common::extract_cookie(&set, "ygg-access").expect("a new session");
    let links = flow::links(&app, &owner).await;
    let id = links[0]["id"].as_i64().expect("identity id");
    let provider = links[0]["provider_id"].as_i64().expect("provider id");
    let admin_proof = session_proof(&state, &admin).await;
    let owner_proof = session_proof(&state, &owner).await;

    // End these specific sessions after authentication, leaving both accounts active.
    for (access, proof) in [(&admin, &admin_proof), (&owner, &owner_proof)] {
        let req = common::request::delete()
            .uri(&format!(
                "/api/v1/auth/sessions/{}",
                proof.session().as_str()
            ))
            .insert_header(common::bearer_header(access))
            .to_request();
        assert_eq!(test::call_service(&app, req).await.status(), 200);
        assert!(
            state
                .accounts()
                .sessions()
                .live(access)
                .await
                .expect("session lookup")
                .is_none()
        );
    }
    for target in [provider, i64::MAX] {
        let error = external::delete_provider(&state, &admin_proof, target)
            .await
            .expect_err("an ended session must sign in again");
        assert_eq!(error.api_error_code(), AsterErrorCode::AuthSignInAgain);
        assert_eq!(error.status_code(), 401);
    }
    let info = AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    };
    let answer = external::delete_link(&state, &owner_proof, id, info)
        .await
        .expect("an ended session sees no link");
    assert_eq!(answer, Unlink::NotLinked);
    assert_eq!(
        external_auth_provider_repo::find_by_id(state.writer_db(), provider)
            .await
            .expect("provider retained")
            .key,
        key
    );
    assert!(
        state
            .accounts()
            .external_identities()
            .find_for_account(owner_proof.account(), IdentityId::new(id))
            .await
            .expect("identity lookup")
            .is_some()
    );
    for action in [
        AuditAction::AdminDeleteExternalAuthProvider,
        AuditAction::UserExternalAuthUnlink,
    ] {
        assert!(
            common::audit_entries(&state, action).await.is_empty(),
            "a refusal audits no removal"
        );
    }
    server.stop(true).await;
}

/// A separate connection holds the actor lock before DELETE arrives. The request has already
/// passed the HTTP guards when the database shows it waiting for the lock.
#[actix_web::test]
async fn provider_deletion_waiting_for_the_actor_observes_a_committed_sign_out() {
    use common::row_locks::{DEADLINE, extra_connection, until_waiting};

    if common::database::configured_test_database_backend()
        == common::database::TestDatabaseBackend::Sqlite
    {
        return; // SQLite serializes writers at BEGIN IMMEDIATE, not a row lock.
    }
    let state = common::setup().await;
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let proof = session_proof(&state, &admin).await;
    let provider = crate::external_auth::insert_provider(
        &state,
        external_auth_provider_model("waiting", "https://issuer.example.test", true),
        None,
    )
    .await;
    let req = common::request::delete()
        .uri(&format!(
            "/api/v1/admin/external-auth/providers/{}",
            provider.id
        ))
        .insert_header(common::bearer_header(&admin))
        .to_request();
    let deletion = common::request::answer(&app, req);
    tokio::pin!(deletion);
    let holder = extra_connection(&state).await;
    let probe = extra_connection(&state).await;
    let kernel = state.accounts();
    with_transaction(&AuthConnection::new(&holder), async |auth| -> aster_yggdrasil::errors::Result<()> {
        let SessionLock::Held(held) = kernel.accounts().lock_session(auth, &proof, Recency::Any).await? else {
            panic!("the actor starts with a live session");
        };
        tokio::select! {
            () = until_waiting(&probe, 1) => (),
            (status, _) = &mut deletion => panic!("DELETE answered {status} before the actor lock was released"),
        }
        assert_eq!(kernel.sessions().sign_out_in(&held).await?, Revocation::Revoked);
        Ok(())
    }).await.expect("sign-out commits before the waiting DELETE resumes");
    let (status, body) = tokio::time::timeout(DEADLINE, deletion)
        .await
        .expect("DELETE resumes");
    assert_eq!(status, 401);
    assert_eq!(body["code"], AsterErrorCode::AuthSignInAgain.as_str());
    assert_eq!(
        external_auth_provider_repo::find_by_id(state.writer_db(), provider.id)
            .await
            .expect("provider retained")
            .key,
        provider.key
    );
    assert!(
        common::audit_entries(&state, AuditAction::AdminDeleteExternalAuthProvider)
            .await
            .is_empty()
    );
}

#[actix_web::test]
async fn cancelling_an_unlink_after_the_delete_keeps_the_identity_without_an_audit() {
    let (mock, server) = start_mock_external_auth_provider().await;
    let state = common::setup().await;
    configure_oidc_public_site_url(&state);
    let app = create_test_app!(state.clone());
    let (admin, _) = register_and_login!(app);
    let key = create_external_auth_provider_with_key(&app, &admin, vouching(&mock.issuer)).await;
    let (_, owner) = flow::assert_signed_in_redirect(&sign_in(&app, &mock, &key).await);
    let set = flow::set_first_password(&app, &owner, "oidc-first-zvpueqes").await;
    assert_eq!(set.status(), 200);
    let owner = common::extract_cookie(&set, "ygg-access").expect("a new session");
    let links = flow::links(&app, &owner).await;
    let id = links[0]["id"].as_i64().expect("identity id");
    let proof = session_proof(&state, &owner).await;
    let scenario = Scenario::new();
    let deleted = scenario
        .arm("external_auth_identities.unlink.deleted")
        .expect("arm the deletion point");
    let task = scenario.spawn_local("unlink", {
        let state = state.clone();
        async move {
            let info = AuditRequestInfo {
                ip_address: None,
                user_agent: None,
            };
            external::delete_link(&state, &proof, id, info).await
        }
    });
    let paused = deleted
        .reached()
        .await
        .expect("identity deleted before commit");
    task.abort();
    assert!(matches!(
        task.join().await,
        Err(InterleaveError::TaskCancelled { .. })
    ));
    drop(paused);
    assert_eq!(flow::links(&app, &owner).await, links);
    assert!(
        common::audit_entries(&state, AuditAction::UserExternalAuthUnlink)
            .await
            .is_empty()
    );
    server.stop(true).await;
}
