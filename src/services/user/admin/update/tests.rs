use aster_yggdrasil_model::types::permission::{PermissionId, PermissionKind, PermissionRegistry};
use aster_yggdrasil_model::types::user::UserRole;

use super::updated_role_and_scopes;

fn registry() -> PermissionRegistry {
    PermissionRegistry::builtin().expect("the built-in permissions register")
}

fn some_admin_area(registry: &PermissionRegistry) -> PermissionId {
    registry
        .by_kind(PermissionKind::AdminArea)
        .next()
        .expect("Yggdrasil registers admin areas")
        .id
        .clone()
}

#[test]
fn a_role_alone_keeps_an_operators_scopes_and_clears_everyone_elses() {
    let registry = registry();
    let scope = some_admin_area(&registry);
    let kept = updated_role_and_scopes(
        &registry,
        UserRole::Operator,
        vec![scope.clone()],
        None,
        None,
    )
    .unwrap();
    assert_eq!(kept, (UserRole::Operator, vec![scope.clone()]));

    let promoted = updated_role_and_scopes(
        &registry,
        UserRole::User,
        Vec::new(),
        Some(UserRole::Operator),
        None,
    )
    .unwrap();
    assert_eq!(promoted, (UserRole::Operator, Vec::new()));

    let demoted = updated_role_and_scopes(
        &registry,
        UserRole::Operator,
        vec![scope],
        Some(UserRole::User),
        None,
    )
    .unwrap();
    assert_eq!(demoted, (UserRole::User, Vec::new()));
}

#[test]
fn scopes_make_an_admin_request_an_operator() {
    let registry = registry();
    let scope = some_admin_area(&registry);
    let changed = updated_role_and_scopes(
        &registry,
        UserRole::User,
        Vec::new(),
        Some(UserRole::Admin),
        Some(vec![scope.clone()]),
    )
    .unwrap();
    assert_eq!(changed, (UserRole::Operator, vec![scope]));
}

/// An administrator sets a required password change and clears it again (AsterForge#720): each
/// direction is written, and each signs the account out everywhere.
#[tokio::test]
async fn an_administrator_requires_and_clears_a_password_change() {
    use aster_forge_auth::sessions::Actor;

    use crate::services::ops::audit::AuditRequestInfo;
    use crate::services::user::admin::{AdminUpdateUserInput, get_user, update_user};

    let state = crate::runtime::test_support::setup_state().await;
    let info = AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    };
    let id = crate::runtime::test_support::create_account(
        &state,
        "forced_user",
        "forced_user@example.org",
        UserRole::User,
    )
    .await
    .id();
    let before = get_user(&state, id).await.unwrap();
    let set = |due| AdminUpdateUserInput {
        must_change_password: Some(due),
        ..AdminUpdateUserInput::default()
    };

    let required = update_user(&state, Actor::Offline, id, set(true), &info)
        .await
        .expect("an administrator requires a password change");
    assert!(required.must_change_password);
    assert!(required.session_version > before.session_version);

    let cleared = update_user(&state, Actor::Offline, id, set(false), &info)
        .await
        .expect("an administrator clears a required password change");
    assert!(!cleared.must_change_password);
    assert!(cleared.session_version > required.session_version);
}

/// The last active administrator is never demoted: the request is refused and nothing changes.
/// With another active administrator, the same demotion goes through.
#[tokio::test]
async fn the_last_active_administrator_is_not_demoted() {
    use aster_forge_auth::sessions::Actor;

    use crate::services::ops::audit::AuditRequestInfo;
    use crate::services::user::admin::{AdminUpdateUserInput, get_user, update_user};

    let state = crate::runtime::test_support::setup_state().await;
    let info = AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    };
    let first = crate::runtime::test_support::create_account(
        &state,
        "first_admin",
        "first_admin@example.org",
        UserRole::Admin,
    )
    .await
    .id();
    let demote = || AdminUpdateUserInput {
        role: Some(UserRole::User),
        username: Some("renamed_admin".to_owned()),
        ..AdminUpdateUserInput::default()
    };

    let refused = update_user(&state, Actor::Offline, first, demote(), &info)
        .await
        .expect_err("the last active administrator keeps the role");
    assert_eq!(
        refused.api_error_code().as_str(),
        "user.last_admin_protected"
    );
    let unchanged = get_user(&state, first).await.unwrap();
    assert_eq!(unchanged.role, UserRole::Admin);
    assert_eq!(
        unchanged.username, "first_admin",
        "nothing in the request applies"
    );

    crate::runtime::test_support::create_account(
        &state,
        "second_admin",
        "second_admin@example.org",
        UserRole::Admin,
    )
    .await;
    let demoted = update_user(&state, Actor::Offline, first, demote(), &info)
        .await
        .expect("another administrator remains");
    assert_eq!(demoted.role, UserRole::User);
    assert_eq!(demoted.username, "renamed_admin");
}

/// The standing and the address (or the activation) are one decision of the standing each:
/// a request naming both is a validation error before anything runs.
#[tokio::test]
async fn the_email_standing_is_decided_in_its_own_request() {
    use super::{AdminEmailStandingAction, ParsedChanges};

    use crate::services::user::admin::AdminUpdateUserInput;

    let state = crate::runtime::test_support::setup_state().await;
    let input =
        |standing: Option<AdminEmailStandingAction>, email: Option<&str>, activate: bool| {
            AdminUpdateUserInput {
                email_standing: standing,
                email: email.map(str::to_owned),
                activate: activate.then_some(true),
                ..AdminUpdateUserInput::default()
            }
        };

    for (name, input) in [
        (
            "an address move beside the standing",
            input(
                Some(AdminEmailStandingAction::Prove),
                Some("moved@example.org"),
                false,
            ),
        ),
        (
            "an activation beside the standing",
            input(Some(AdminEmailStandingAction::Unprove), None, true),
        ),
    ] {
        let Some(error) = ParsedChanges::parse(&state, &input).await.err() else {
            panic!("{name} should have been refused");
        };
        assert_eq!(
            error.api_error_code().as_str(),
            "user.email_standing_conflict"
        );
    }

    // The standing alone parses into its Forge change.
    let parsed = ParsedChanges::parse(
        &state,
        &input(Some(AdminEmailStandingAction::Unprove), None, false),
    )
    .await
    .expect("the standing alone is one decision");
    let changes = parsed.changes();
    assert_eq!(changes.len(), 1);
    assert!(matches!(
        changes.first(),
        Some(aster_forge_auth::accounts::lifecycle::AdminChange::Unprove)
    ));
}

#[test]
fn administration_refusal_answers_the_fallback_code() {
    assert_eq!(
        super::administration_refused().api_error_code().as_str(),
        "user.change_refused"
    );
}
