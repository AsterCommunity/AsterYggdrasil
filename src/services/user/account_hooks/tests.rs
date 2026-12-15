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
        (AdminAction::Create, AuditAction::AdminCreateUser),
        (
            AdminAction::WaivePasswordChange,
            AuditAction::AdminUpdateUser,
        ),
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
    assert_eq!(
        audit_action(AccountEvent::AccessReviewFinished),
        AuditAction::UserFinishAccessReview
    );
}

/// The hook Forge asks before an administrative change: with one active administrator, deleting
/// or disabling that account is refused, and creating an account or another change is allowed.
#[tokio::test]
async fn the_last_administrator_is_neither_deleted_nor_disabled() {
    use aster_forge_auth::AuthConnection;
    use aster_forge_auth::accounts::lifecycle::{AdminChange, Permission};
    use aster_forge_auth::accounts::{AccountLock, AccountStatus, AdminActor, NewAccount};
    use aster_forge_auth::flows::{AccountHooks, AdminRequest};
    use aster_forge_validation::email::NormalizedEmail;
    use aster_yggdrasil_model::types::user::UserRole;

    use crate::runtime::AccountRuntimeState as _;
    use crate::runtime::test_support::{TEST_ACCOUNT_PASSWORD, create_account, setup_state};

    let state = setup_state().await;
    let admin = create_account(&state, "lastadmin", "last@example.test", UserRole::Admin).await;
    let hooks = super::YggdrasilAccountHooks::new(
        state.accounts().accounts().clone(),
        state.runtime_config().clone(),
    );
    let username = crate::runtime::accounts::USERNAME_POLICY
        .parse("newcomer")
        .unwrap();
    let email = NormalizedEmail::parse("newcomer@example.test").unwrap();
    let password = state
        .accounts()
        .credentials()
        .hash_new_password(TEST_ACCOUNT_PASSWORD)
        .await
        .unwrap();
    let new = NewAccount {
        username: &username,
        email: &email,
        password: &password,
        must_change_password: false,
    };

    let answers = aster_forge_db::transaction::with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> crate::errors::Result<_> {
            let AccountLock::Held(held) = state
                .accounts()
                .accounts()
                .lock(auth, aster_forge_auth::AccountId::new(admin.id))
                .await?
            else {
                panic!("the administrator exists");
            };
            let target = held.account();
            let ask = |request| {
                hooks.may_administer_in(held.auth().transaction(), AdminActor::Offline, request)
            };
            Ok([
                ask(AdminRequest::Delete { target }).await?,
                ask(AdminRequest::Change {
                    target,
                    change: &AdminChange::Status(AccountStatus::Disabled),
                })
                .await?,
                ask(AdminRequest::Change {
                    target,
                    change: &AdminChange::Status(AccountStatus::Active),
                })
                .await?,
                ask(AdminRequest::Create { new: &new }).await?,
            ])
        },
    )
    .await
    .unwrap();

    assert_eq!(
        answers,
        [
            Permission::Refused,
            Permission::Refused,
            Permission::Allowed,
            Permission::Allowed,
        ]
    );
}
