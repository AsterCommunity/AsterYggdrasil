//! An administrator changes an account: one batch through Forge's administration
//! (`AccountFlows::administer_in`: name, address, temporary password, status, whether a
//! password change is due, ending every session), all or nothing, and Yggdrasil's role and operator
//! scopes in the same transaction, under the same locks.
//!
//! Who may change whom is `admin_actor`'s rule: Forge asks it for the batch (`may_administer_in`),
//! and the role change asks it here. Administrators manage each other; the last active
//! administrator cannot be disabled (Forge asks `may_administer_in`) or demoted (checked here, with
//! the same guard) and keeps the instance administrable.

use aster_forge_auth::AccountId;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::lifecycle::{AdminChange, OtherWaysIn, PasswordChangeDue};
use aster_forge_auth::credentials::NewPasswordHash;
use aster_forge_auth::flows::AdminOutcome;
use aster_forge_auth::sessions::{Actor, AdminLock, Recency};
use aster_forge_db::transaction::with_transaction_effects;
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::identity::username::Username;
use aster_yggdrasil_model::types::permission::{PermissionId, PermissionRegistry};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use sea_orm::Set;

use super::{
    AdminEmailStandingAction, AdminUpdateUserInput, AdminUserInfo, account_status, get_user,
};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{account_profile_repo, user_group_repo, user_operator_scope_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{MailRuntimeState, SharedRuntimeState};
use aster_forge_mail::MailOutboxWake;

use crate::services::auth::local;
use crate::services::ops::audit::AuditRequestInfo;
use crate::services::user::admin_actor::{self, AdminAct};
use crate::services::user::admin_guard::{self, GuardVerdict, GuardedAction};

/// The role and scopes an update leaves, from the stored ones and the request: operator scopes
/// make an operator (an `admin` request with scopes is downgraded), a plain user has none.
fn updated_role_and_scopes(
    registry: &PermissionRegistry,
    existing_role: UserRole,
    existing_scopes: Vec<PermissionId>,
    requested_role: Option<UserRole>,
    requested_scopes: Option<Vec<PermissionId>>,
) -> Result<(UserRole, Vec<PermissionId>)> {
    if let Some(scopes) = &requested_scopes {
        super::validate_admin_area_permissions(registry, scopes)?;
    }
    let role = requested_role.unwrap_or(existing_role);
    Ok(match (role, requested_scopes) {
        (UserRole::Admin | UserRole::Operator, Some(scopes)) => (UserRole::Operator, scopes),
        (UserRole::User, _) => (UserRole::User, Vec::new()),
        (UserRole::Admin, None) => (UserRole::Admin, Vec::new()),
        // An operator keeps its scopes unless the request names new ones; one who just became
        // an operator starts without any.
        (UserRole::Operator, None) if existing_role == UserRole::Operator => {
            (UserRole::Operator, existing_scopes)
        }
        (UserRole::Operator, None) => (UserRole::Operator, Vec::new()),
    })
}

/// The request's account changes, parsed and hashed before the transaction.
struct ParsedChanges {
    username: Option<Username>,
    email: Option<NormalizedEmail>,
    password: Option<NewPasswordHash>,
    status: Option<UserStatus>,
    password_change: Option<PasswordChangeDue>,
    standing: Option<AdminEmailStandingAction>,
    activate: bool,
}

impl ParsedChanges {
    async fn parse<S: SharedRuntimeState>(state: &S, input: &AdminUpdateUserInput) -> Result<Self> {
        let username = input
            .username
            .as_deref()
            .map(|value| {
                USERNAME_POLICY.parse(value.trim()).map_err(|_| {
                    AsterError::validation_error_code(
                        AsterErrorCode::AuthUsernameInvalid,
                        "username must be 4-16 letters, numbers, underscores or hyphens",
                    )
                })
            })
            .transpose()?;
        let email = input
            .email
            .as_deref()
            .map(|value| {
                NormalizedEmail::parse(value.trim()).map_err(|_| {
                    AsterError::validation_error_code(
                        AsterErrorCode::AuthEmailInvalid,
                        "email address is invalid",
                    )
                })
            })
            .transpose()?;
        // Argon2 runs before the transaction: the locks are never held across a hash.
        let password = match input.password.as_deref() {
            Some(password) => Some(
                state
                    .accounts()
                    .credentials()
                    .hash_new_password(password)
                    .await
                    .map_err(local::new_password_error)?,
            ),
            None => None,
        };
        // One decision of the standing per batch: Forge refuses a prove or an unprove beside an
        // activation or an address move before asking the product; the request answers a clear
        // validation error instead of the batch refusal.
        if input.email_standing.is_some() && (input.activate == Some(true) || input.email.is_some())
        {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::UserEmailStandingConflict,
                "the email standing and the address or the activation are decided in separate \
                 requests",
            ));
        }
        Ok(Self {
            username,
            email,
            password,
            status: input.status,
            // The administrator's call either way (AsterForge#720): a required change is set or
            // cleared as asked.
            password_change: input.must_change_password.map(|due| {
                if due {
                    PasswordChangeDue::Required
                } else {
                    PasswordChangeDue::Waived
                }
            }),
            standing: input.email_standing,
            activate: input.activate == Some(true),
        })
    }

    fn changes(&self) -> Vec<AdminChange<'_>> {
        let mut changes = Vec::new();
        // An account stuck awaiting activation (its activation mail can't arrive) is recovered
        // here; Forge applies a batch in its canonical order, so a rename may come with it.
        if self.activate {
            changes.push(AdminChange::Activate);
        }
        match self.standing {
            Some(AdminEmailStandingAction::Prove) => changes.push(AdminChange::Prove),
            Some(AdminEmailStandingAction::Unprove) => changes.push(AdminChange::Unprove),
            None => {}
        }
        if let Some(status) = self.status {
            changes.push(AdminChange::Status(account_status(status)));
        }
        if let Some(username) = &self.username {
            changes.push(AdminChange::Rename(username));
        }
        if let Some(email) = &self.email {
            changes.push(AdminChange::Email(email));
        }
        if let Some(hash) = &self.password {
            changes.push(AdminChange::TemporaryPassword(hash, OtherWaysIn::Keep));
        }
        match (self.password.is_some(), self.password_change) {
            // A temporary password already makes the change due.
            (true, Some(PasswordChangeDue::Required)) | (_, None) => {}
            (_, Some(due)) => changes.push(AdminChange::PasswordChange(due)),
        }
        changes
    }
}

/// How an administrative write ended, decided inside its transaction and answered after the
/// commit (a refusal's audit commits too).
enum Answer {
    Written,
    Refused(AsterError),
}

fn refusal(outcome: AdminOutcome) -> Option<AsterError> {
    match outcome {
        AdminOutcome::Done | AdminOutcome::NothingToDo => None,
        AdminOutcome::UsernameTaken => Some(AsterError::validation_error_code(
            AsterErrorCode::AuthUsernameExists,
            "username already exists",
        )),
        AdminOutcome::EmailTaken => Some(AsterError::validation_error_code(
            AsterErrorCode::AuthEmailExists,
            "email already in use",
        )),
        AdminOutcome::AwaitsActivation => Some(AsterError::validation_error_code(
            AsterErrorCode::AuthPendingActivation,
            "activate the account before renaming it",
        )),
        AdminOutcome::Refused => Some(administration_refused()),
    }
}

/// The answer to a change Yggdrasil's hook refused: the account is not the actor's to administer
/// (`admin_actor`), or it is the last active administrator.
pub(super) fn administration_refused() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::UserChangeRefused,
        "this change was refused: an operator administers ordinary users only, and the last \
         active administrator cannot be disabled, demoted or deleted",
    )
}

/// The answer to withdrawing the initial administrator's proven address: the proof is the
/// instance's recovery anchor, so it stays proven (a prove is allowed, the withdrawal is not).
fn initial_admin_email_standing() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::AuthInitialAdminEmailStandingBlocked,
        "the initial administrator's address stays proven: withdrawing the proof would take the \
         instance's recovery anchor down",
    )
}

/// The answer to demoting the last active administrator.
pub(super) fn last_administrator() -> AsterError {
    AsterError::auth_forbidden_code(
        AsterErrorCode::UserLastAdminProtected,
        "the last active administrator cannot be disabled, demoted or deleted",
    )
}

pub(in crate::services::user) fn sign_in_again() -> AsterError {
    AsterError::auth_unauthorized_code(
        AsterErrorCode::AuthSignInAgain,
        "sign in again to manage accounts",
    )
}

/// Applies a partial update to an account as `actor`, all or nothing. A password, a status, a
/// required password change, a new name or address go through Forge's administration (which
/// ends the account's sessions where they should end, and mails the notices); the role and the
/// operator scopes are Yggdrasil's, written in the same transaction once Forge took the batch.
pub async fn update_user<S>(
    state: &S,
    actor: Actor<'_>,
    id: i64,
    input: AdminUpdateUserInput,
    info: &AuditRequestInfo,
) -> Result<AdminUserInfo>
where
    S: SharedRuntimeState + MailRuntimeState,
{
    let parsed = ParsedChanges::parse(state, &input).await?;
    let changes = parsed.changes();
    let kernel = state.accounts();
    let (accounts, flows) = (kernel.accounts(), kernel.flows());
    let registry = state.permission_registry();
    let target = AccountId::new(id);
    // The transaction records no product effects: its effects are the mail wake. A change that
    // mails (a temporary password) arms it and the boundary notifies the dispatcher; a refusal
    // or a rollback wakes nothing.
    let answer = with_transaction_effects(
        &AuthConnection::new(state.writer_db()),
        MailOutboxWake::new(state.mail_outbox_wakeup().clone()),
        async |auth, wake| -> Result<Answer> {
            let held = match accounts
                .lock_for_admin(auth, &actor, target, Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found_code(
                        AsterErrorCode::UserNotFound,
                        format!("user #{id}"),
                    ));
                }
            };
            let txn = held.auth().transaction();
            // Forge holds the live account: a live account always has its profile row, so a
            // missing one is an inconsistent database, not a missing user.
            let profile = account_profile_repo::lock_by_id(&txn, id)
                .await?
                .ok_or_else(|| {
                    tracing::error!(user_id = id, "live account has no account_profiles row");
                    AsterError::internal_error(format!(
                        "live account #{id} has no account_profiles row"
                    ))
                })?;
            let role_change = input.role.is_some() || input.operator_scopes.is_some();
            // Roles and permissions are the administrators' to change.
            if role_change
                && !admin_actor::may(
                    admin_actor::standing_in(&txn, admin_actor::admin_actor(&actor)).await?,
                    AdminAct::AssignRights,
                )
            {
                return Ok(Answer::Refused(admin_actor::not_permitted()));
            }
            let new_role = if role_change {
                let existing_scopes = user_operator_scope_repo::list_for_user(&txn, id).await?;
                let (role, scopes) = updated_role_and_scopes(
                    registry,
                    profile.role,
                    existing_scopes,
                    input.role,
                    input.operator_scopes.clone(),
                )?;
                if profile.role == UserRole::Admin
                    && role != UserRole::Admin
                    && admin_guard::verdict_in(&txn, accounts, target, GuardedAction::Demote)
                        .await?
                        == GuardVerdict::LastAdministrator
                {
                    return Ok(Answer::Refused(last_administrator()));
                }
                Some((role, scopes))
            } else {
                None
            };
            // The group must exist when the request names one; moving into the default group
            // stores no explicit membership (`None`), matching every account without a group.
            let group_change = match input.user_group_id {
                Some(group_id) => {
                    // Lock the target group: a concurrent deletion counts its members and
                    // deletes the row under this lock, so the assignment either lands before the
                    // deletion (which then refuses with `not_empty`) or sees the group gone.
                    let group = user_group_repo::lock_by_id(&txn, group_id)
                        .await?
                        .ok_or_else(|| {
                            AsterError::record_not_found_code(
                                AsterErrorCode::UserGroupNotFound,
                                format!("user group #{group_id}"),
                            )
                        })?;
                    Some((!group.is_default).then_some(group.id))
                }
                None => None,
            };
            // Forge's refusal answer carries no reason; read the reason under the same locks
            // so the client gets the specific code (forbidden actor, initial admin or last
            // administrator).
            let actor_may_manage = admin_actor::may(
                admin_actor::standing_in(&txn, admin_actor::admin_actor(&actor)).await?,
                AdminAct::Manage {
                    target: profile.role,
                },
            );
            let disabling_last_admin = actor_may_manage
                && profile.role == UserRole::Admin
                && parsed.status == Some(UserStatus::Disabled)
                && admin_guard::verdict_in(&txn, accounts, target, GuardedAction::Disable).await?
                    == GuardVerdict::LastAdministrator;
            let administered = flows.administer_in(held, &changes, info, wake).await?;
            if let Some(refused) = refusal(administered.outcome()) {
                // A withdrawal the actor may otherwise make hits the initial-administrator guard
                // (the account hook): answer it with its stable code. Forge has already audited
                // the refusal.
                if !actor_may_manage {
                    return Ok(Answer::Refused(admin_actor::not_permitted()));
                }
                if parsed.standing == Some(AdminEmailStandingAction::Unprove) && id == 1 {
                    return Ok(Answer::Refused(initial_admin_email_standing()));
                }
                if disabling_last_admin {
                    return Ok(Answer::Refused(last_administrator()));
                }
                return Ok(Answer::Refused(refused));
            }
            if new_role.is_some() || group_change.is_some() {
                let held = administered.into_held();
                let txn = held.auth().transaction();
                let now = held.locked_at();
                let mut active: aster_yggdrasil_model::entities::account_profile::ActiveModel =
                    profile.into_row().into();
                if let Some((role, scopes)) = new_role {
                    active.role = Set(role);
                    user_operator_scope_repo::replace_for_user(&txn, id, &scopes, now).await?;
                }
                if let Some(group_id) = group_change {
                    active.user_group_id = Set(group_id);
                }
                active.updated_at = Set(now);
                account_profile_repo::update(&txn, active).await?;
            }
            Ok(Answer::Written)
        },
    )
    .await?;
    match answer {
        // A mailed change's dispatcher wake ran at the transaction boundary.
        Answer::Written => {
            let user = get_user(state, id).await?;
            tracing::debug!(user_id = id, "admin user updated");
            Ok(user)
        }
        Answer::Refused(error) => {
            tracing::debug!(
                user_id = id,
                reason = error.api_error_code().as_str(),
                "admin user update rejected"
            );
            Err(error)
        }
    }
}

/// Ends every session of the account ("sign out everywhere"): its session version moves.
pub async fn revoke_user_sessions<S>(
    state: &S,
    actor: Actor<'_>,
    id: i64,
    info: &AuditRequestInfo,
) -> Result<()>
where
    S: SharedRuntimeState + MailRuntimeState,
{
    let kernel = state.accounts();
    let (accounts, flows) = (kernel.accounts(), kernel.flows());
    let answer = with_transaction_effects(
        &AuthConnection::new(state.writer_db()),
        MailOutboxWake::new(state.mail_outbox_wakeup().clone()),
        async |auth, wake| -> Result<Option<AsterError>> {
            let held = match accounts
                .lock_for_admin(auth, &actor, AccountId::new(id), Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found_code(
                        AsterErrorCode::UserNotFound,
                        format!("user #{id}"),
                    ));
                }
            };
            let administered = flows
                .administer_in(held, &[AdminChange::EndSessions], info, wake)
                .await?;
            Ok(refusal(administered.outcome()))
        },
    )
    .await?;
    match answer {
        None => {
            tracing::debug!(user_id = id, "admin user sessions revoked");
            Ok(())
        }
        Some(error) => {
            tracing::debug!(
                user_id = id,
                reason = error.api_error_code().as_str(),
                "admin user session revoke rejected"
            );
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests;
