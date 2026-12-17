use aster_yggdrasil_model::types::user::UserRole;

use super::{ActorStanding, AdminAct, may};

/// The standing an account of `role` acts with.
const fn standing_of(role: UserRole) -> ActorStanding {
    match role {
        UserRole::Admin => ActorStanding::Administrator,
        UserRole::Operator => ActorStanding::Operator,
        UserRole::User => ActorStanding::Other,
    }
}

/// Every act, against a target of `target` where it has one.
fn acts(target: UserRole) -> [AdminAct; 5] {
    [
        AdminAct::Manage { target },
        AdminAct::AssignRights,
        AdminAct::Create { role: target },
        AdminAct::Invite,
        AdminAct::ReleaseName,
    ]
}

/// The rule as a table: actor (administrator, operator, ordinary user) × target (administrator,
/// operator, ordinary user, itself) × act. An account managing itself is a target of its own role.
#[test]
fn the_rule_as_a_table() {
    // (actor, target, itself, [manage, assign rights, create, invite, release name])
    let table: [(UserRole, UserRole, bool, [bool; 5]); 12] = [
        (UserRole::Admin, UserRole::Admin, false, [true; 5]),
        (UserRole::Admin, UserRole::Operator, false, [true; 5]),
        (UserRole::Admin, UserRole::User, false, [true; 5]),
        (UserRole::Admin, UserRole::Admin, true, [true; 5]),
        (
            UserRole::Operator,
            UserRole::Admin,
            false,
            [false, false, false, true, false],
        ),
        (
            UserRole::Operator,
            UserRole::Operator,
            false,
            [false, false, false, true, false],
        ),
        (
            UserRole::Operator,
            UserRole::User,
            false,
            [true, false, true, true, false],
        ),
        (
            UserRole::Operator,
            UserRole::Operator,
            true,
            [false, false, false, true, false],
        ),
        (UserRole::User, UserRole::Admin, false, [false; 5]),
        (UserRole::User, UserRole::Operator, false, [false; 5]),
        (UserRole::User, UserRole::User, false, [false; 5]),
        (UserRole::User, UserRole::User, true, [false; 5]),
    ];
    for (actor, target, itself, expected) in table {
        // An account managing itself is a target of its own role.
        assert!(!itself || actor == target, "{actor:?} itself");
        for (act, allowed) in acts(target).into_iter().zip(expected) {
            assert_eq!(
                may(standing_of(actor), act),
                allowed,
                "{actor:?} → {target:?} (itself: {itself}): {act:?}"
            );
        }
    }
}
