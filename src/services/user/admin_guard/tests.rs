use aster_forge_auth::accounts::lifecycle::Permission;

use super::{AdministratorStanding, GuardVerdict, GuardedAction, judge};

const ACTIONS: [GuardedAction; 3] = [
    GuardedAction::Disable,
    GuardedAction::Demote,
    GuardedAction::Delete,
];

#[test]
fn the_last_active_administrator_is_never_disabled_demoted_or_deleted() {
    for action in ACTIONS {
        assert_eq!(
            judge(AdministratorStanding::Active { others: 0 }, action),
            GuardVerdict::LastAdministrator,
            "{action:?}"
        );
    }
}

#[test]
fn another_administrator_or_anyone_else_may_be() {
    for action in ACTIONS {
        assert_eq!(
            judge(AdministratorStanding::Active { others: 1 }, action),
            GuardVerdict::Allowed
        );
        assert_eq!(
            judge(AdministratorStanding::Unguarded, action),
            GuardVerdict::Allowed
        );
    }
}

#[test]
fn a_last_administrator_is_a_refusal_for_forge() {
    assert_eq!(Permission::from(GuardVerdict::Allowed), Permission::Allowed);
    assert_eq!(
        Permission::from(GuardVerdict::LastAdministrator),
        Permission::Refused
    );
}
