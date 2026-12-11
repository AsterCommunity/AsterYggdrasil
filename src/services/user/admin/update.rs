//! An administrator changes an account: one batch through Forge's administration
//! (`AccountFlows::administer_in`: name, address, temporary password, status, a required
//! password change, ending every session), all or nothing, and Yggdrasil's role and operator
//! scopes in the same transaction, under the same locks.
//!
//! Every administrator may manage every other one; the only rule is the last active
//! administrator, who cannot be disabled (Forge asks `may_administer_in`) or demoted (checked
//! here, with the same guard) and keeps the instance administrable.

use aster_forge_auth::AccountId;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::lifecycle::{AdminChange, OtherWaysIn};
use aster_forge_auth::credentials::NewPasswordHash;
use aster_forge_auth::flows::AdminOutcome;
use aster_forge_auth::sessions::{Actor, AdminLock, Recency};
use aster_forge_db::transaction::with_transaction;
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::identity::username::Username;
use aster_yggdrasil_model::types::permission::{PermissionId, PermissionRegistry};
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use sea_orm::{ActiveModelTrait, Set};

use super::{AdminUpdateUserInput, AdminUserInfo, account_status, get_user};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{account_profile_repo, user_operator_scope_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{MailRuntimeState, SharedRuntimeState};
use crate::services::auth::local;
use crate::services::ops::audit::AuditRequestInfo;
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
    require_password_change: bool,
    activate: bool,
}

impl ParsedChanges {
    async fn parse<S: SharedRuntimeState>(state: &S, input: &AdminUpdateUserInput) -> Result<Self> {
        // Forge's administration has no change that waives a required password change: it clears
        // when the account sets a new password. Asking to clear it refuses the whole request
        // before anything is hashed or written.
        if input.must_change_password == Some(false) {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::AuthPasswordChangeWaiverUnsupported,
                "a required password change can't be cleared; it clears when the user sets a new password",
            ));
        }
        let username = input
            .username
            .as_deref()
            .map(|value| {
                USERNAME_POLICY.parse(value.trim()).map_err(|_| {
                    AsterError::validation_error(
                        "username must be 4-16 letters, numbers, underscores or hyphens",
                    )
                })
            })
            .transpose()?;
        let email = input
            .email
            .as_deref()
            .map(|value| {
                NormalizedEmail::parse(value.trim())
                    .map_err(|_| AsterError::validation_error("email address is invalid"))
            })
            .transpose()?;
        // Argon2 runs before the transaction: the locks are never held across a hash.
        let password = match input.password.as_deref() {
            Some(password) => {
                local::validate_password(password)?;
                Some(
                    state
                        .accounts()
                        .credentials()
                        .hash_new_password(password)
                        .await
                        .map_err(aster_forge_auth::flows::FlowError::<AsterError>::from)?
                        .ok_or_else(|| {
                            AsterError::validation_error_code(
                                AsterErrorCode::AuthPasswordPolicyFailed,
                                "password must be 8-128 characters",
                            )
                        })?,
                )
            }
            None => None,
        };
        Ok(Self {
            username,
            email,
            password,
            status: input.status,
            require_password_change: input.must_change_password == Some(true),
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
        if let Some(status) = self.status {
            changes.push(AdminChange::Status(account_status(status)));
        }
        if let Some(username) = &self.username {
            changes.push(AdminChange::Rename(username));
        }
        if let Some(email) = &self.email {
            changes.push(AdminChange::Email(email));
        }
        match &self.password {
            Some(hash) => changes.push(AdminChange::TemporaryPassword(hash, OtherWaysIn::Keep)),
            None if self.require_password_change => {
                changes.push(AdminChange::RequirePasswordChange);
            }
            None => {}
        }
        changes
    }
}

/// How an administrative write ended, decided inside its transaction and answered after the
/// commit (a refusal's audit commits too).
enum Answer {
    Written { mailed: bool },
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
        AdminOutcome::Refused => Some(last_administrator()),
    }
}

/// Yggdrasil's one refusal of an administrative change: the last active administrator.
pub(super) fn last_administrator() -> AsterError {
    AsterError::auth_forbidden(
        "the last active administrator cannot be disabled, demoted or deleted",
    )
}

pub(super) fn sign_in_again() -> AsterError {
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
    let answer = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Answer> {
            let held = match accounts
                .lock_for_admin(auth, &actor, target, Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found(format!("user #{id}")));
                }
            };
            let txn = held.auth().transaction();
            let profile = account_profile_repo::lock_by_id(&txn, id)
                .await?
                .ok_or_else(|| AsterError::record_not_found(format!("user #{id}")))?;
            let role_change = input.role.is_some() || input.operator_scopes.is_some();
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
            let administered = flows.administer_in(held, &changes, info).await?;
            if let Some(refused) = refusal(administered.outcome()) {
                return Ok(Answer::Refused(refused));
            }
            let mailed = administered.mailed();
            if let Some((role, scopes)) = new_role {
                let held = administered.into_held();
                let txn = held.auth().transaction();
                let now = held.locked_at();
                let mut active: aster_yggdrasil_model::entities::account_profile::ActiveModel =
                    profile.into();
                active.role = Set(role);
                active.updated_at = Set(now);
                active.update(&txn).await?;
                user_operator_scope_repo::replace_for_user(&txn, id, &scopes).await?;
            }
            Ok(Answer::Written { mailed })
        },
    )
    .await?;
    match answer {
        Answer::Written { mailed } => {
            if mailed {
                state.mail_outbox_wakeup().notify();
            }
            get_user(state, id).await
        }
        Answer::Refused(error) => Err(error),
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
    S: SharedRuntimeState,
{
    let kernel = state.accounts();
    let (accounts, flows) = (kernel.accounts(), kernel.flows());
    let answer = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Option<AsterError>> {
            let held = match accounts
                .lock_for_admin(auth, &actor, AccountId::new(id), Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found(format!("user #{id}")));
                }
            };
            let administered = flows
                .administer_in(held, &[AdminChange::EndSessions], info)
                .await?;
            Ok(refusal(administered.outcome()))
        },
    )
    .await?;
    answer.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests;
