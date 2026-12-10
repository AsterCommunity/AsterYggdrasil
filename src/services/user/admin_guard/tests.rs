use super::{AdministratorStanding, GuardVerdict, GuardedAction, judge};

const ACTIONS: [GuardedAction; 3] = [
    GuardedAction::Disable,
    GuardedAction::Demote,
    GuardedAction::Delete,
];

#[test]
fn the_protected_administrator_is_never_disabled_demoted_or_deleted() {
    for action in ACTIONS {
        assert_eq!(
            judge(AdministratorStanding::Protected, action),
            GuardVerdict::ProtectedAdministrator,
            "{action:?}"
        );
    }
}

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
fn every_refusal_is_forbidden() {
    assert!(GuardVerdict::Allowed.into_result().is_ok());
    for verdict in [
        GuardVerdict::ProtectedAdministrator,
        GuardVerdict::LastAdministrator,
    ] {
        assert!(verdict.into_result().is_err(), "{verdict:?}");
    }
}
