//! Password change service.

use actix_web::HttpRequest;

use super::shared::{is_email_verified, store_password_hash_in_connection, validate_password};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::user_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{
    DatabaseRuntimeState, PermissionRegistryRuntimeState, RuntimeConfigRuntimeState,
    SharedRuntimeState,
};
use crate::services::{auth::local, ops::audit};
use aster_forge_db::transaction;
use aster_yggdrasil_model::entities::user;

fn ensure_password_change_allowed(user: &user::Model) -> Result<()> {
    if !user.status.is_active() {
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthUserDisabled,
            "user is disabled",
        ));
    }
    if !is_email_verified(user) {
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthPendingActivation,
            "account email activation is pending",
        ));
    }
    Ok(())
}

/// Changes a user's password after verifying the current one: rehashes the
/// new password, bumps the session version, and revokes all sessions so other
/// devices must re-authenticate. Returns the post-change account state.
///
/// Both Argon2 operations (verifying the current password, hashing the new
/// one) run before the transaction so the user-row lock is never held across
/// them. The transaction then locks the row and requires `password_hash` and
/// `session_version` to be unchanged since verification; a concurrent
/// password change, reset or session revocation aborts with
/// `auth.token_invalid`, because the verified credentials (and the caller's
/// session) are no longer current.
pub async fn change_password<S>(
    state: &S,
    user_id: i64,
    current_password: &str,
    new_password: &str,
) -> Result<local::AuthUserInfo>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let verified = verify_password_change(state, user_id, current_password, new_password).await?;
    let user = commit_password_change(state, verified).await?;
    local::auth_user_info(state, state.reader_db(), user).await
}

/// Credentials verified outside the row lock, with the new hash computed.
struct VerifiedPasswordChange {
    snapshot: user::Model,
    new_hash: aster_forge_auth::PasswordHash,
}

async fn verify_password_change<S>(
    state: &S,
    user_id: i64,
    current_password: &str,
    new_password: &str,
) -> Result<VerifiedPasswordChange>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let snapshot = user_repo::find_by_id(state.writer_db(), user_id).await?;
    ensure_password_change_allowed(&snapshot)?;
    if !local::verify_user_password(state, current_password, &snapshot.password_hash).await? {
        return Err(AsterError::auth_invalid_credentials("wrong password"));
    }
    if current_password == new_password {
        return Err(AsterError::validation_error(
            "new password must be different from current password",
        ));
    }
    validate_password(new_password)?;
    let new_hash = local::hash_password_with_runtime(state, new_password).await?;
    Ok(VerifiedPasswordChange { snapshot, new_hash })
}

async fn commit_password_change<S>(
    state: &S,
    verified: VerifiedPasswordChange,
) -> Result<user::Model>
where
    S: DatabaseRuntimeState,
{
    let VerifiedPasswordChange { snapshot, new_hash } = verified;
    let user_id = snapshot.id;
    transaction::with_transaction(state.writer_db(), async |txn| {
        let locked = user_repo::lock_by_id(txn, user_id)
            .await?
            .ok_or_else(|| AsterError::record_not_found(format!("user #{user_id}")))?;
        if locked.password_hash != snapshot.password_hash
            || locked.session_version != snapshot.session_version
        {
            return Err(AsterError::auth_unauthorized_code(
                AsterErrorCode::AuthTokenInvalid,
                "account credentials changed during the password change; sign in again",
            ));
        }
        // Status can change while Argon2 runs; decide on the locked row.
        ensure_password_change_allowed(&locked)?;
        // Read after the account lock: the time dates the change and the revocations.
        let now = state.clock().now(&locked)?;
        store_password_hash_in_connection(txn, now, user_id, new_hash).await?;
        user_repo::revoke_sessions_for_user(txn, now, user_id).await?;
        // Re-read so the response carries the post-write
        // must_change_password=false and bumped session_version.
        user_repo::find_by_id(txn, user_id).await
    })
    .await
}

/// [`change_password`] plus a user audit entry attributed to the request.
pub async fn change_password_with_audit<S>(
    state: &S,
    req: &HttpRequest,
    user_id: i64,
    current_password: &str,
    new_password: &str,
) -> Result<local::AuthUserInfo>
where
    S: PermissionRegistryRuntimeState + SharedRuntimeState,
{
    let user = change_password(state, user_id, current_password, new_password).await?;
    let audit_ctx = audit::AuditContext::from_request(req, user.id);
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserChangePassword,
        audit::AuditEntityType::User,
        Some(user.id),
        Some(&user.username),
        None,
    )
    .await;
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::{commit_password_change, verify_password_change};
    use crate::api::error_code::AsterErrorCode;
    use crate::db::repository::user_repo;
    use crate::runtime::test_support::wall_now;
    use aster_yggdrasil_model::types::user::UserRole;
    use sea_orm::IntoActiveModel;

    #[tokio::test]
    async fn a_change_committed_after_verification_aborts_the_stale_change() {
        let state = crate::runtime::test_support::setup_state().await;
        let hash =
            crate::services::auth::local::hash_password_with_runtime(&state, "old-password-1234")
                .await
                .unwrap();
        let user = user_repo::create(
            state.writer_db(),
            wall_now(),
            "changer",
            "changer@example.test",
            hash.as_str(),
            UserRole::User,
        )
        .await
        .unwrap();
        let mut verified = user_repo::find_by_id(state.writer_db(), user.id)
            .await
            .unwrap()
            .into_active_model();
        verified.email_verified_at = sea_orm::Set(Some(wall_now()));
        sea_orm::ActiveModelTrait::update(verified, state.writer_db())
            .await
            .unwrap();

        // Both changes verify the same credentials before either commits.
        let winner = verify_password_change(&state, user.id, "old-password-1234", "winner-1234")
            .await
            .unwrap();
        let loser = verify_password_change(&state, user.id, "old-password-1234", "loser-12345")
            .await
            .unwrap();

        commit_password_change(&state, winner).await.unwrap();
        let error = commit_password_change(&state, loser).await.unwrap_err();
        assert_eq!(error.api_error_code(), AsterErrorCode::AuthTokenInvalid);
    }
}
