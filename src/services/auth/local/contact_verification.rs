//! Contact verification flows on Forge's one-time verification tokens: email change, password
//! reset, register activation.
//!
//! An email address belongs to an account only once its ownership is confirmed: the unique
//! index on `users.email` is the one arbiter. A pending email change reserves nothing. The
//! address a confirmation writes lives only in the server-side token (its target);
//! `users.pending_email` merely shows the owner what they last asked for, and nothing resolves
//! an account by it.
//!
//! Every write takes the account row lock first, then the cooldown, then the token, in one
//! `with_auth_transaction` call (Forge's lock order), and mail is queued in the same
//! transaction, so a rolled-back request sends nothing and starts no cooldown.

mod links;
mod recovery;

use aster_forge_auth::stage::{Cooldown, NoAccount, Open, Token};
use aster_forge_auth::verification::{
    CooldownDecision, CooldownSubject, LinkSecret, VerificationSubject, VerificationTarget,
};
use aster_forge_auth::{AccountId, AuthTxn, with_auth_transaction};
use aster_forge_db::lock::Locked;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil_model::entities::user;
use aster_yggdrasil_model::types::auth::VerificationPurpose;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use super::shared::{AuthUserInfo, auth_user_info, is_email_verified};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::user_repo;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::runtime::{
    DatabaseRuntimeState, PermissionRegistryRuntimeState, RuntimeConfigRuntimeState,
};
use crate::services::mail::outbox::enqueue;
use crate::services::mail::template::MailTemplatePayload;

pub use links::{CONTACT_CHANGE, PASSWORD_RESET, REGISTER_ACTIVATION};
use links::{lock_active_user, map_confirmed_email_write_error, retry_after_seconds};
pub(super) use recovery::issue_activation_link;
pub use recovery::{
    PasswordResetRequestResult, RecoveryAccount, RegisterActivationResendOutcome,
    confirm_password_reset, request_password_reset, resend_register_activation,
};

/// Rows one expired-token cleanup pass removes at most, per table.
const CLEANUP_BATCH: u32 = 10_000;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Result of consuming a contact verification link.
pub struct ContactVerificationConfirmResult {
    /// Purpose the consumed token was issued for (register activation or
    /// contact change).
    pub purpose: VerificationPurpose,
    /// Account the token was issued to.
    pub user_id: i64,
    /// Address the token targets (current or newly confirmed email).
    pub target: String,
}

/// Outcome of starting or resending an email change.
#[derive(Debug)]
pub enum EmailChangeOutcome {
    /// The request was recorded: a confirmation link went to a free address, or a notice to
    /// an address another account owns. Both answer the same.
    Requested(AuthUserInfo),
    /// The account asked for an email change too recently; nothing was sent or changed.
    CoolingDown {
        /// Whole seconds until the account may ask again.
        retry_after_seconds: u64,
    },
}

/// Starts an email change to `new_email`.
///
/// The response never reveals whether the address is registered: a free address gets a
/// confirmation link (superseding any earlier change link), an address another account owns
/// gets a notice that someone tried to use it (and any earlier link is revoked); both answer
/// [`EmailChangeOutcome::Requested`] with the address shown as pending. Nothing is reserved:
/// whoever confirms an address first owns it. The account's cooldown refuses a request with
/// [`EmailChangeOutcome::CoolingDown`]; the address's cooldown, shared by every account, skips
/// the mail silently so a third party's inbox cannot be flooded.
pub async fn request_email_change<S>(
    state: &S,
    user_id: i64,
    new_email: &str,
) -> Result<EmailChangeOutcome>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let normalized = NormalizedEmail::parse(new_email)?;
    with_auth_transaction(state.writer_db(), async |auth| -> Result<_> {
        let txn = auth.transaction();
        let existing = lock_active_user(&txn, user_id).await?;
        record_email_change(state, auth, &existing, &normalized).await
    })
    .await
}

/// Sends the email change the account last asked for again: the same request to the
/// displayed pending address, under the same cooldown. The pending address is read from the
/// locked account row, so a resend never replaces a newer request with an older address.
/// `None` when no change is pending.
pub async fn resend_email_change<S>(state: &S, user_id: i64) -> Result<Option<EmailChangeOutcome>>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    with_auth_transaction(state.writer_db(), async |auth| -> Result<_> {
        let txn = auth.transaction();
        let existing = lock_active_user(&txn, user_id).await?;
        let Some(pending_email) = existing.pending_email.as_deref() else {
            return Ok(None);
        };
        let normalized = NormalizedEmail::parse(pending_email)?;
        record_email_change(state, auth, &existing, &normalized)
            .await
            .map(Some)
    })
    .await
}

/// The email change step both entry points run inside their transaction, after locking the
/// account row (`existing`): the checks, both cooldowns, the displayed pending address, the
/// link or notice and its mail, and the answer, built in the transaction so a committed
/// change never answers with a read error.
async fn record_email_change<S>(
    state: &S,
    auth: AuthTxn<'_, Open, NoAccount>,
    existing: &Locked<'_, user::Model>,
    normalized: &NormalizedEmail,
) -> Result<EmailChangeOutcome>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    crate::config::local_email_policy::LocalEmailPolicy::from_runtime_config(
        state.runtime_config(),
    )
    .check(normalized.as_str())?;
    let policy =
        crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
            state.runtime_config(),
        )?;
    let lifetime = policy.contact_change_ttl;
    let period = policy.resend_cooldown;
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let stores = state.forge_stores();
    let txn = auth.transaction();
    if !is_email_verified(existing) {
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthPendingActivation,
            "account must be activated before changing email",
        ));
    }
    if existing.email == normalized.as_str() {
        return Err(AsterError::validation_error(
            "new email must be different from current email",
        ));
    }
    let account = auth.account_locked(AccountId::new(existing.id));
    let subject = VerificationSubject::account_of(&account)?;
    let owned_elsewhere = user_repo::find_by_email(&txn, normalized.as_str())
        .await?
        .is_some();
    let cooling = account.advance::<Cooldown>();
    let cooldowns = &stores.verification_cooldowns;
    if let CooldownDecision::CoolingDown { retry_after } = cooldowns
        .try_start_in(
            &cooling,
            &CONTACT_CHANGE,
            &[CooldownSubject::Subject(&subject)],
            period,
        )
        .await?
    {
        return Ok(EmailChangeOutcome::CoolingDown {
            retry_after_seconds: retry_after_seconds(retry_after),
        });
    }
    let address_ready = matches!(
        cooldowns
            .try_start_in(
                &cooling,
                &CONTACT_CHANGE,
                &[CooldownSubject::Address(normalized)],
                period,
            )
            .await?,
        CooldownDecision::Started
    );
    let token = cooling.advance::<Token>();
    // Read after the account lock: the time dates the displayed pending address.
    let now = state.clock().now(existing)?;
    // Targeted update: only the displayed pending address changes; a
    // full-row write-back would revert concurrent admin changes.
    user::Entity::update_many()
        .col_expr(
            user::Column::PendingEmail,
            sea_orm::sea_query::Expr::value(Some(normalized.as_str().to_owned())),
        )
        .col_expr(
            user::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(Some(now)),
        )
        .filter(user::Column::Id.eq(existing.id))
        .exec(&txn)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let tokens = &stores.verification_tokens;
    if owned_elsewhere {
        // Another account owns the address: no link can ever confirm it, so the earlier
        // change link is revoked and the address learns someone tried to use it.
        tokens.revoke_in(&token, &CONTACT_CHANGE, &subject).await?;
        if address_ready {
            enqueue(
                state,
                &txn,
                normalized.as_str(),
                None,
                MailTemplatePayload::contact_change_address_in_use(normalized.as_str(), &site_name),
            )
            .await?;
        }
    } else {
        let target = VerificationTarget::new(normalized.as_str())?;
        let issued = tokens
            .issue_link_in(&token, &CONTACT_CHANGE, &subject, Some(&target), lifetime)
            .await?;
        if address_ready {
            enqueue(
                state,
                &txn,
                normalized.as_str(),
                Some(&existing.username),
                MailTemplatePayload::contact_change_confirmation(
                    &existing.username,
                    issued.secret().expose(),
                    &site_name,
                ),
            )
            .await?;
        }
    }
    let updated = user_repo::find_by_id(&txn, existing.id).await?;
    Ok(EmailChangeOutcome::Requested(
        auth_user_info(state, &txn, updated).await?,
    ))
}

/// Consumes a register-activation or email-change link. Register activation marks the
/// account email verified; an email change writes the token's target to `users.email` (its
/// unique index decides ownership: when another account confirmed the address first, the
/// confirmation fails with `auth.email_exists` and nothing changes) and notifies the old
/// address. Password-reset links are not accepted here; they go through
/// [`confirm_password_reset`].
pub async fn confirm_contact_verification<S>(
    state: &S,
    token: &str,
) -> Result<ContactVerificationConfirmResult>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let invalid =
        || AsterError::contact_verification_invalid("contact verification link is invalid");
    let secret = LinkSecret::parse(token).ok_or_else(invalid)?;
    let tokens = &state.forge_stores().verification_tokens;
    let (purpose, found) = match tokens.find_link(&REGISTER_ACTIVATION, &secret).await? {
        Some(found) => (VerificationPurpose::RegisterActivation, found),
        None => (
            VerificationPurpose::ContactChange,
            tokens
                .find_link(&CONTACT_CHANGE, &secret)
                .await?
                .ok_or_else(invalid)?,
        ),
    };
    let account = found.subject().account().ok_or_else(invalid)?;
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    with_auth_transaction(state.writer_db(), async |auth| -> Result<_> {
        // Locked read: both branches write the user row, so the decision serializes against
        // concurrent admin writes and other confirmations.
        let txn = auth.transaction();
        let user = user_repo::lock_by_id(&txn, account.get())
            .await?
            .ok_or_else(|| AsterError::contact_verification_invalid("account no longer exists"))?;
        if !user.status.is_active() {
            return Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthUserDisabled,
                "user is disabled",
            ));
        }
        let token = auth.account_locked(account).advance::<Token>();
        let record = tokens
            .consume_link_in(&token, found)
            .await?
            .ok_or_else(|| {
                AsterError::contact_verification_invalid(
                    "contact verification link has already been used",
                )
            })?;
        let target = record
            .target()
            .map(|target| target.value().to_owned())
            .ok_or_else(invalid)?;
        match purpose {
            VerificationPurpose::RegisterActivation => {
                if user.email != target {
                    return Err(AsterError::contact_verification_invalid(
                        "contact verification target mismatch",
                    ));
                }
                if user.email_verified_at.is_none() {
                    // Read after the account lock: the time dates the activation.
                    let now = state.clock().now(&user)?;
                    user::Entity::update_many()
                        .col_expr(
                            user::Column::EmailVerifiedAt,
                            sea_orm::sea_query::Expr::value(Some(now)),
                        )
                        .col_expr(
                            user::Column::UpdatedAt,
                            sea_orm::sea_query::Expr::value(Some(now)),
                        )
                        .filter(user::Column::Id.eq(user.id))
                        .exec(&txn)
                        .await
                        .map_aster_err(AsterError::database_operation)?;
                }
            }
            VerificationPurpose::ContactChange => {
                confirm_email_change(state, &token, &user, &target, &site_name).await?;
            }
            VerificationPurpose::PasswordReset => return Err(invalid()),
        }
        Ok(ContactVerificationConfirmResult {
            purpose,
            user_id: user.id,
            target,
        })
    })
    .await
}

/// Writes a confirmed email change: the policy is checked again (a domain blocked since the
/// request never lands), `users.email` takes the target with the unique index arbitrating, the
/// displayed pending address is cleared, and the old address is notified. `user` is the
/// account row the caller locked; the clock is read under that lock.
async fn confirm_email_change<S>(
    state: &S,
    token: &aster_forge_auth::AuthTxn<'_, Token>,
    user: &Locked<'_, user::Model>,
    target: &str,
    site_name: &str,
) -> Result<()>
where
    S: DatabaseRuntimeState,
    S: RuntimeConfigRuntimeState,
{
    crate::config::local_email_policy::LocalEmailPolicy::from_runtime_config(
        state.runtime_config(),
    )
    .check(target)?;
    if user.email == target {
        return Ok(());
    }
    let now = state.clock().now(user)?;
    let txn = token.transaction();
    // Targeted update: only the contact fields change.
    user::Entity::update_many()
        .col_expr(
            user::Column::Email,
            sea_orm::sea_query::Expr::value(target.to_owned()),
        )
        .col_expr(
            user::Column::PendingEmail,
            sea_orm::sea_query::Expr::value::<Option<String>>(None),
        )
        .col_expr(
            user::Column::EmailVerifiedAt,
            sea_orm::sea_query::Expr::value(Some(now)),
        )
        .col_expr(
            user::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(Some(now)),
        )
        .filter(user::Column::Id.eq(user.id))
        .exec(&txn)
        .await
        .map_err(map_confirmed_email_write_error)?;
    enqueue(
        state,
        &txn,
        &user.email,
        Some(&user.username),
        MailTemplatePayload::contact_change_notice(&user.username, &user.email, target, site_name),
    )
    .await?;
    Ok(())
}

/// Deletes expired verification tokens and finished send cooldowns. Returns the number of
/// rows removed; intended for the cleanup task.
pub async fn cleanup_expired_contact_verification_tokens<S: DatabaseRuntimeState>(
    state: &S,
) -> Result<u64> {
    let stores = state.forge_stores();
    let limit = aster_forge_utils::numbers::non_zero_u32(CLEANUP_BATCH);
    let tokens = stores.verification_tokens.delete_expired(limit).await?;
    let cooldowns = stores.verification_cooldowns.delete_expired(limit).await?;
    Ok(tokens.saturating_add(cooldowns))
}

/// Revokes every verification token of a deleted account, after the deletion committed. The
/// account row is gone, so no request can lock it and issue a new token meanwhile; without
/// this, a link mailed before the deletion would name the id of an account that may reuse it.
/// Failures are logged: the tokens stay unusable while no account has the id.
pub async fn revoke_verification_tokens_of_deleted_account<S: DatabaseRuntimeState>(
    state: &S,
    user_id: i64,
) {
    let tokens = &state.forge_stores().verification_tokens;
    let result = with_auth_transaction(state.writer_db(), async |auth| -> Result<u64> {
        let token = auth
            .account_locked(AccountId::new(user_id))
            .advance::<Token>();
        let subject = VerificationSubject::account_of(&token)?;
        Ok(tokens.revoke_subject_in(&token, &subject).await?)
    })
    .await;
    if let Err(error) = result {
        tracing::warn!(
            user_id,
            error = %error,
            "failed to revoke the verification tokens of a deleted account"
        );
    }
}

/// One email change step, decided inside the transaction.
#[cfg(test)]
mod tests;
