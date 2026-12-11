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

/// Clearing a required password change is refused with its own code, and the whole request with
/// it: the flag stays, and the rename, status, role and temporary password sent alongside are not
/// applied (the session version does not move either).
#[tokio::test]
async fn clearing_a_required_password_change_is_refused_and_changes_nothing() {
    use aster_forge_auth::sessions::Actor;
    use aster_yggdrasil_model::types::user::UserStatus;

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
    let required = update_user(
        &state,
        Actor::Offline,
        id,
        AdminUpdateUserInput {
            must_change_password: Some(true),
            ..AdminUpdateUserInput::default()
        },
        &info,
    )
    .await
    .expect("an administrator requires a password change");
    assert!(required.must_change_password);

    let refused = update_user(
        &state,
        Actor::Offline,
        id,
        AdminUpdateUserInput {
            username: Some("renamed_user".to_owned()),
            password: Some("another-password-1".to_owned()),
            role: Some(UserRole::Operator),
            status: Some(UserStatus::Disabled),
            must_change_password: Some(false),
            ..AdminUpdateUserInput::default()
        },
        &info,
    )
    .await
    .expect_err("clearing a required password change is refused");
    assert_eq!(
        refused.api_error_code().as_str(),
        "auth.password_change_waiver_unsupported"
    );

    let after = get_user(&state, id).await.unwrap();
    assert!(after.must_change_password, "the change is still required");
    assert_eq!(after.username, required.username);
    assert_eq!(after.role, UserRole::User);
    assert_eq!(after.status, UserStatus::Active);
    assert_eq!(after.session_version, required.session_version);
}
