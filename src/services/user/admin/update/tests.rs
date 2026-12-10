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
