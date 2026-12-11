use aster_forge_auth::accounts::lifecycle::{AccountEvent, AdminAction};
use aster_yggdrasil_model::types::audit::AuditAction;

use super::{administered_action, audit_action};

#[test]
fn every_admin_action_has_an_audit_action_and_refusals_share_one() {
    let cases = [
        (AdminAction::Disable, AuditAction::AdminDisableUser),
        (AdminAction::Delete, AuditAction::AdminDeleteUser),
        (
            AdminAction::EndSessions,
            AuditAction::AdminRevokeUserSessions,
        ),
        (AdminAction::Enable, AuditAction::AdminUpdateUser),
        (AdminAction::Rename, AuditAction::AdminUpdateUser),
        (AdminAction::ReleaseName, AuditAction::AdminUpdateUser),
    ];
    for (action, expected) in cases {
        assert_eq!(administered_action(action), expected, "{action:?}");
        assert_eq!(
            audit_action(AccountEvent::Administered(action)),
            expected,
            "{action:?}"
        );
        assert_eq!(
            audit_action(AccountEvent::AdministrationRefused(action)),
            AuditAction::AdminChangeRefused,
            "{action:?}"
        );
    }
}

#[test]
fn account_events_keep_the_actions_recorded_before_the_adoption() {
    assert_eq!(
        audit_action(AccountEvent::ResetMailed),
        AuditAction::UserRequestPasswordReset
    );
    assert_eq!(
        audit_action(AccountEvent::Activated),
        AuditAction::UserConfirmRegistration
    );
    assert_eq!(
        audit_action(AccountEvent::PasswordReset),
        AuditAction::UserConfirmPasswordReset
    );
    assert_eq!(
        audit_action(AccountEvent::PasswordChanged),
        AuditAction::UserChangePassword
    );
    assert_eq!(
        audit_action(AccountEvent::EmailChanged),
        AuditAction::UserConfirmEmailChange
    );
    assert_eq!(
        audit_action(AccountEvent::IdentityLinked),
        AuditAction::UserExternalAuthLink
    );
}
