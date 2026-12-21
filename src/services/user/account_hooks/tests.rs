use crate::runtime::AccountRuntimeState as _;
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
        (AdminAction::Prove, AuditAction::AdminProveEmail),
        (AdminAction::Unprove, AuditAction::AdminUnproveEmail),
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
        audit_action(AccountEvent::IdentityUnlinked),
        AuditAction::UserExternalAuthUnlink
    );
    assert_eq!(
        audit_action(AccountEvent::AccessReviewFinished),
        AuditAction::UserFinishAccessReview
    );
}

/// Yggdrasil's hooks over `state`, as the account kernel builds them.
fn hooks_of(state: &crate::runtime::AppState) -> super::YggdrasilAccountHooks {
    use std::sync::Arc;

    use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState};

    super::YggdrasilAccountHooks::new(
        state.accounts().accounts().clone(),
        state.runtime_config().clone(),
        crate::services::commit_effects::EffectHandles::new(
            Arc::clone(CacheRuntimeState::cache(state)),
            DatabaseRuntimeState::writer_db(state).clone(),
            DatabaseRuntimeState::clock(state).clone(),
            Arc::clone(TextureStorageRuntimeState::texture_storage(state)),
        ),
    )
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
    let hooks = hooks_of(&state);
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
        status: AccountStatus::Active,
    };

    let answers = aster_forge_db::transaction::with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> crate::errors::Result<_> {
            let AccountLock::Held(held) = state
                .accounts()
                .accounts()
                .lock(auth, aster_forge_auth::AccountId::new(admin.id()))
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

/// Releasing a deleted account's name never takes an administrator away: with one active
/// administrator left, the hook allows it, as it allows a creation.
#[tokio::test]
async fn releasing_a_deleted_name_is_allowed_with_one_administrator_left() {
    use aster_forge_auth::AuthConnection;
    use aster_forge_auth::accounts::AdminActor;
    use aster_forge_auth::accounts::lifecycle::Permission;
    use aster_forge_auth::flows::{AccountHooks, AdminRequest};
    use aster_forge_auth::sessions::{Actor, DeletedAdminLock, Recency};
    use aster_yggdrasil_model::types::user::UserRole;

    use crate::runtime::test_support::{create_account, setup_state};
    use crate::services::ops::audit::AuditRequestInfo;

    let state = setup_state().await;
    create_account(&state, "lastadmin", "last@example.test", UserRole::Admin).await;
    let leaver = create_account(&state, "leaver", "leaver@example.test", UserRole::User)
        .await
        .id();
    let info = AuditRequestInfo {
        ip_address: None,
        user_agent: None,
    };
    crate::services::user::admin::delete_user(&state, Actor::Offline, leaver, &info)
        .await
        .expect("the user is deleted");
    let hooks = hooks_of(&state);

    let answer = aster_forge_db::transaction::with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> crate::errors::Result<_> {
            let DeletedAdminLock::Held(held) = state
                .accounts()
                .accounts()
                .lock_deleted_for_admin(
                    auth,
                    &Actor::Offline,
                    aster_forge_auth::AccountId::new(leaver),
                    Recency::Any,
                )
                .await?
            else {
                panic!("the account is deleted");
            };
            hooks
                .may_administer_in(
                    held.auth().transaction(),
                    AdminActor::Offline,
                    AdminRequest::ReleaseName {
                        target: held.target(),
                    },
                )
                .await
        },
    )
    .await
    .unwrap();

    assert_eq!(answer, Permission::Allowed);
}

/// The initial administrator's address may be proven, never unproven: its proof is the
/// instance's recovery anchor. Another account's withdrawal is the hook's to allow (Forge
/// decides what the unchecked standing answers).
#[tokio::test]
async fn the_initial_administrators_proof_is_withdrawn_by_nobody() {
    use aster_forge_auth::AuthConnection;
    use aster_forge_auth::accounts::lifecycle::{AdminChange, Permission};
    use aster_forge_auth::accounts::{AccountLock, AdminActor};
    use aster_forge_auth::flows::{AccountHooks, AdminRequest};
    use aster_yggdrasil_model::types::user::UserRole;

    use crate::runtime::AccountRuntimeState as _;
    use crate::runtime::test_support::{create_account, setup_state};

    let state = setup_state().await;
    // The first account of the instance: the one first-run setup would create.
    let initial = create_account(
        &state,
        "initialadmin",
        "initial@example.test",
        UserRole::Admin,
    )
    .await
    .id();
    let other = create_account(&state, "otheradmin", "other@example.test", UserRole::Admin)
        .await
        .id();
    assert_eq!(initial, 1, "the first account is the initial administrator");
    let hooks = hooks_of(&state);

    /// The hook's answer to `change` on the account `target`, under its lock.
    async fn ask(
        state: &crate::runtime::AppState,
        hooks: &super::YggdrasilAccountHooks,
        target: i64,
        change: &AdminChange<'static>,
    ) -> Permission {
        aster_forge_db::transaction::with_transaction(
            &AuthConnection::new(state.writer_db()),
            async |auth| -> crate::errors::Result<Permission> {
                let AccountLock::Held(held) = state
                    .accounts()
                    .accounts()
                    .lock(auth, aster_forge_auth::AccountId::new(target))
                    .await?
                else {
                    panic!("the account exists");
                };
                hooks
                    .may_administer_in(
                        held.auth().transaction(),
                        AdminActor::Offline,
                        AdminRequest::Change {
                            target: held.account(),
                            change,
                        },
                    )
                    .await
            },
        )
        .await
        .unwrap()
    }

    assert_eq!(
        ask(&state, &hooks, initial, &AdminChange::Prove).await,
        Permission::Allowed,
        "the proof may be asserted"
    );
    assert_eq!(
        ask(&state, &hooks, initial, &AdminChange::Unprove).await,
        Permission::Refused,
        "the proof of the recovery anchor is never withdrawn"
    );
    assert_eq!(
        ask(&state, &hooks, other, &AdminChange::Unprove).await,
        Permission::Allowed,
        "another account's withdrawal is not this guard's"
    );
}
