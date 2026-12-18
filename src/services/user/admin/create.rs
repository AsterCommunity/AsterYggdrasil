//! An administrator creates an account through Forge's flow (`AccountFlows::create_account_in`,
//! AsterForge#716): the address assumed (an administrator waives the proof), the creation audited
//! with the administrator as actor, and Yggdrasil's profile row and operator scopes written in
//! the same transaction.

use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::{Created, NewAccount};
use aster_forge_auth::sessions::{Actor, Recency};
use aster_forge_db::transaction::with_transaction;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil_model::types::user::{UserRole, UserStatus};
use rand::RngExt;

use super::update::sign_in_again;
use super::{
    AdminCreateUserInput, AdminUpdateUserInput, CreateAdminUserOutput, delete_user, get_user,
    role_and_scopes, update_user,
};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::account_profile_repo::{self, NewAccountProfile};
use crate::db::repository::user_operator_scope_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;
use crate::runtime::{MailRuntimeState, SharedRuntimeState, TaskQueueRuntimeState};
use crate::services::auth::local;
use crate::services::ops::audit::AuditRequestInfo;
use crate::services::user::admin_actor::{self, AdminAct};

const GENERATED_PASSWORD_LENGTH: usize = 24;
const GENERATED_PASSWORD_UPPERCASE: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const GENERATED_PASSWORD_LOWERCASE: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const GENERATED_PASSWORD_DIGITS: &[u8] = b"23456789";
const GENERATED_PASSWORD_SYMBOLS: &[u8] = b"!@#$%^&*-_+=";
const GENERATED_PASSWORD_CHARSET: &[u8] =
    b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_+=";

/// A temporary password with at least one character of every class, shuffled.
fn generate_temporary_password() -> String {
    let mut rng = rand::rng();
    let mut bytes = Vec::with_capacity(GENERATED_PASSWORD_LENGTH);
    for charset in [
        GENERATED_PASSWORD_UPPERCASE,
        GENERATED_PASSWORD_LOWERCASE,
        GENERATED_PASSWORD_DIGITS,
        GENERATED_PASSWORD_SYMBOLS,
    ] {
        let index = rng.random_range(0..charset.len());
        bytes.push(charset[index]);
    }
    while bytes.len() < GENERATED_PASSWORD_LENGTH {
        let index = rng.random_range(0..GENERATED_PASSWORD_CHARSET.len());
        bytes.push(GENERATED_PASSWORD_CHARSET[index]);
    }
    for index in (1..bytes.len()).rev() {
        let swap_index = rng.random_range(0..=index);
        bytes.swap(index, swap_index);
    }
    bytes.into_iter().map(char::from).collect()
}

/// Disables `account_id`, created by `create_user` just above in its own transaction, through
/// the administration under `actor`. Disabling is a second transaction because Forge's
/// `create_account_in` always creates an active account; if it is refused (for example an
/// administrator promoted the account between the two writes), the creation is rolled back by
/// deleting the account as the server (`Actor::Offline`), and the refusal is returned. The
/// account never remains active after a reported failure for the `Disabled` status.
async fn disable_created_user<S>(
    state: &S,
    actor: Actor<'_>,
    account_id: i64,
    info: &AuditRequestInfo,
) -> Result<super::AdminUserInfo>
where
    S: SharedRuntimeState + MailRuntimeState + TaskQueueRuntimeState,
{
    match update_user(
        state,
        actor,
        account_id,
        AdminUpdateUserInput {
            status: Some(UserStatus::Disabled),
            ..AdminUpdateUserInput::default()
        },
        info,
    )
    .await
    {
        Ok(user) => Ok(user),
        Err(error) => {
            tracing::error!(
                user_id = account_id,
                error = %error,
                "account created disabled could not be disabled; deleting the new account"
            );
            match delete_user(state, Actor::Offline, account_id, info).await {
                Ok(_) => Err(error),
                Err(cleanup) => {
                    tracing::error!(
                        user_id = account_id,
                        error = %cleanup,
                        "deleting a created account after a refused disable also failed"
                    );
                    Err(cleanup)
                }
            }
        }
    }
}

/// Creates an account, generating and returning a temporary password when none is supplied (a
/// password change is then due), normalizing the role against the requested operator scopes. An
/// account created disabled is disabled by `actor` right after, through the administration; if
/// that fails (for example an administrator promoted the new account between the two writes),
/// the new account is deleted and the error returned, so the request never leaves an account
/// active that it reported as created.
pub async fn create_user<S>(
    state: &S,
    actor: Actor<'_>,
    input: AdminCreateUserInput,
    info: &AuditRequestInfo,
) -> Result<CreateAdminUserOutput>
where
    S: SharedRuntimeState + MailRuntimeState + TaskQueueRuntimeState,
{
    let AdminCreateUserInput {
        username,
        email,
        password,
        role,
        operator_scopes,
        status,
        must_change_password,
    } = input;
    let explicit_password = password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let generated_password = explicit_password
        .is_none()
        .then(generate_temporary_password);
    let password = generated_password
        .as_deref()
        .or(explicit_password)
        .ok_or_else(|| AsterError::internal_error("temporary password generation failed"))?;
    let username = USERNAME_POLICY.parse(username.trim()).map_err(|_| {
        AsterError::validation_error(
            "username must be 4-16 letters, numbers, underscores or hyphens",
        )
    })?;
    let email = NormalizedEmail::parse(email.trim())
        .map_err(|_| AsterError::validation_error("email address is invalid"))?;
    let (role, operator_scopes) =
        role_and_scopes(state.permission_registry(), role, operator_scopes)?;
    let must_change_password =
        generated_password.is_some() || must_change_password.unwrap_or(false);
    // The policy check and Argon2 run before the transaction.
    let password_hash = state
        .accounts()
        .credentials()
        .hash_new_password(password)
        .await
        .map_err(local::new_password_error)?;
    let flows = state.accounts().flows();
    let account_id = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Option<i64>> {
            let new = NewAccount {
                username: &username,
                email: &email,
                password: &password_hash,
                must_change_password,
            };
            match flows
                .create_account_in(auth, &actor, new, Recency::Any, info)
                .await?
            {
                Created::Held(created) => {
                    let id = created.account().id().get();
                    let txn = created.auth().transaction();
                    // Forge's creation carries no role: the account's is judged here, under the
                    // actor's lock (an operator creates ordinary users only). A refusal rolls the
                    // creation back.
                    admin_actor::ensure_in(&txn, &actor, AdminAct::Create { role }).await?;
                    account_profile_repo::create(
                        &txn,
                        NewAccountProfile {
                            id,
                            role,
                            display_name: None,
                            now: created.locked_at(),
                        },
                    )
                    .await?;
                    if role == UserRole::Operator {
                        user_operator_scope_repo::replace_for_user(
                            &txn,
                            id,
                            &operator_scopes,
                            created.locked_at(),
                        )
                        .await?;
                    }
                    Ok(Some(id))
                }
                Created::UsernameTaken => Err(AsterError::validation_error_code(
                    AsterErrorCode::AuthUsernameExists,
                    "username already exists",
                )),
                Created::EmailTaken(_) => Err(AsterError::validation_error_code(
                    AsterErrorCode::AuthEmailExists,
                    "email already in use",
                )),
                Created::SignInAgain => Err(sign_in_again()),
                // Forge audited the refusal in this transaction: commit it, then answer.
                Created::Refused => Ok(None),
            }
        },
    )
    .await?
    // Yggdrasil's hook refused the creation (`admin_actor`): Forge audited it.
    .ok_or_else(admin_actor::not_permitted)?;
    let user = match status {
        UserStatus::Active => get_user(state, account_id).await?,
        UserStatus::Disabled => disable_created_user(state, actor, account_id, info).await?,
    };
    tracing::debug!(user_id = account_id, "admin user created");
    Ok(CreateAdminUserOutput {
        user,
        generated_password,
    })
}

#[cfg(test)]
mod tests;
