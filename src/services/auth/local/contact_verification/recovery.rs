//! Anonymous recovery flows: password reset and register activation resend, plus the
//! activation link registration issues.

use aster_forge_auth::stage::{Account, Cooldown, Token};
use aster_forge_auth::verification::{
    CooldownDecision, CooldownSubject, LinkSecret, VerificationSubject, VerificationTarget,
};
use aster_forge_auth::{AccountId, AuthTxn, with_auth_transaction};
use aster_forge_validation::email::NormalizedEmail;
use aster_forge_validation::login::LoginIdentifier;
use aster_yggdrasil_model::entities::user;

use super::super::shared::{
    AuthUserInfo, auth_user_info, hash_password_with_runtime, is_email_verified,
    store_password_hash_in_connection, validate_password,
};
use super::links::{PASSWORD_RESET, REGISTER_ACTIVATION, cooldown_period, link_lifetime};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::user_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{
    DatabaseRuntimeState, PermissionRegistryRuntimeState, RuntimeConfigRuntimeState,
};
use crate::services::mail::outbox::enqueue;
use crate::services::mail::template::MailTemplatePayload;

#[derive(Debug, Clone)]
/// Internal result of a password reset request; the route layer replies
/// identically regardless of whether the account exists (anti-enumeration).
pub struct PasswordResetRequestResult {
    /// Account info for audit logging when a reset email was sent (or the
    /// request hit the cooldown); `None` when the address is unknown,
    /// the account is ineligible, and no email went out.
    pub user: Option<AuthUserInfo>,
}

#[derive(Debug, Clone)]
/// Outcome of an activation-email resend; distinguishes the reasons a resend
/// was skipped so the route layer can pick status codes without guessing.
pub enum RegisterActivationResendOutcome {
    /// Activation email was queued for the pending account.
    Sent(AuthUserInfo),
    /// No account matches the identifier.
    EmailNotFound,
    /// The account's email is already verified; nothing to resend.
    AlreadyActive,
    /// The account exists but is disabled.
    AccountDisabled,
    /// An activation email was sent recently; the resend cooldown has not elapsed.
    Cooldown,
    /// The account email is rejected by the local email policy.
    EmailPolicyRejected,
}

/// Emails a password reset link when the address belongs to an active,
/// verified account, under the reset cooldown of the account and the address.
/// Callers must present a uniform response so account existence is not
/// revealed; a cooldown answers the same as a send.
pub async fn request_password_reset<S>(state: &S, email: &str) -> Result<PasswordResetRequestResult>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let normalized = NormalizedEmail::parse(email)?;
    let Some(candidate) = user_repo::find_by_email(state.writer_db(), normalized.as_str()).await?
    else {
        return Ok(PasswordResetRequestResult { user: None });
    };
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let lifetime = link_lifetime(policy.password_reset_ttl_secs)?;
    let period = cooldown_period(policy.password_reset_request_cooldown_secs)?;
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let stores = state.forge_stores();
    // `None`: ineligible, nothing sent. `Some`: a reset email was queued or
    // the request hit the cooldown; both are audited the same way.
    let eligible = with_auth_transaction(state.writer_db(), async |auth| -> Result<_> {
        // Eligibility and cooldown are decided on the locked row, so a concurrent email change
        // cannot redirect the link to an address the account no longer owns. The stores read
        // their clock after their own locks; this flow reads none itself.
        let txn = auth.transaction();
        let Some(user) = user_repo::lock_by_id(&txn, candidate.id).await? else {
            return Ok(None);
        };
        let user = user.into_row();
        if !user.status.is_active()
            || !is_email_verified(&user)
            || user.email != normalized.as_str()
        {
            return Ok(None);
        }
        let account = auth.account_locked(AccountId::new(user.id));
        let subject = VerificationSubject::account_of(&account)?;
        let cooling = account.advance::<Cooldown>();
        let decision = stores
            .verification_cooldowns
            .try_start_in(
                &cooling,
                &PASSWORD_RESET,
                &[
                    CooldownSubject::Subject(&subject),
                    CooldownSubject::Address(&normalized),
                ],
                period,
            )
            .await?;
        if let CooldownDecision::CoolingDown { .. } = decision {
            return Ok(Some(user));
        }
        let token = cooling.advance::<Token>();
        let target = VerificationTarget::new(user.email.clone())?;
        let issued = stores
            .verification_tokens
            .issue_link_in(&token, &PASSWORD_RESET, &subject, Some(&target), lifetime)
            .await?;
        enqueue(
            state,
            &txn,
            &user.email,
            Some(&user.username),
            MailTemplatePayload::password_reset(
                &user.username,
                issued.secret().expose(),
                &site_name,
            ),
        )
        .await?;
        Ok(Some(user))
    })
    .await?;
    let user = match eligible {
        Some(user) => Some(auth_user_info(state, user).await?),
        None => None,
    };
    Ok(PasswordResetRequestResult { user })
}

/// Consumes a single-use password reset link, sets the new password
/// (bumping the session version so old tokens go stale), and enqueues a
/// reset notice to the account email.
pub async fn confirm_password_reset<S>(
    state: &S,
    token: &str,
    new_password: &str,
) -> Result<AuthUserInfo>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    validate_password(new_password)?;
    let invalid = || AsterError::contact_verification_invalid("password reset link is invalid");
    let secret = LinkSecret::parse(token).ok_or_else(invalid)?;
    let tokens = &state.forge_stores().verification_tokens;
    let found = tokens
        .find_link(&PASSWORD_RESET, &secret)
        .await?
        .ok_or_else(invalid)?;
    let account = found.subject().account().ok_or_else(invalid)?;

    // Hash before the transaction: Argon2 must not run while the user-row
    // lock below is held.
    let new_hash = hash_password_with_runtime(state, new_password).await?;
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let updated = with_auth_transaction(state.writer_db(), async |auth| -> Result<_> {
        let txn = auth.transaction();
        let existing_user = user_repo::lock_by_id(&txn, account.get())
            .await?
            .ok_or_else(|| AsterError::contact_verification_invalid("account no longer exists"))?;
        if !existing_user.status.is_active() {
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
                    "password reset link has already been used",
                )
            })?;
        let target_matches = record
            .target()
            .is_some_and(|target| target.value() == existing_user.email);
        if !is_email_verified(&existing_user) || !target_matches {
            return Err(AsterError::contact_verification_invalid(
                "password reset request no longer exists",
            ));
        }
        // Read after the account lock: the time dates the new password hash.
        let now = state.clock().now(&existing_user)?;
        store_password_hash_in_connection(&txn, now, existing_user.id, new_hash).await?;
        // Re-read so the response carries the post-write
        // must_change_password=false.
        let updated = user_repo::find_by_id(&txn, existing_user.id).await?;
        enqueue(
            state,
            &txn,
            &updated.email,
            Some(&updated.username),
            MailTemplatePayload::password_reset_notice(&updated.username, &site_name),
        )
        .await?;
        Ok(updated)
    })
    .await?;
    auth_user_info(state, updated).await
}

/// Resends the registration activation email for an unverified account,
/// subject to the resend cooldown and local email policy; never creates or
/// mutates the account.
pub async fn resend_register_activation<S>(
    state: &S,
    identifier: &str,
) -> Result<RegisterActivationResendOutcome>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    // An identifier that is neither an address nor a valid username names
    // no account.
    let Ok(identifier) =
        LoginIdentifier::parse(identifier, &crate::config::auth_runtime::USERNAME_POLICY)
    else {
        return Ok(RegisterActivationResendOutcome::EmailNotFound);
    };
    let Some(candidate) =
        user_repo::find_by_login_identifier(state.writer_db(), &identifier).await?
    else {
        return Ok(RegisterActivationResendOutcome::EmailNotFound);
    };
    with_auth_transaction(state.writer_db(), async |auth| -> Result<_> {
        // Decided on the locked row: concurrent resends serialize here, so
        // only the first one passes the cooldown and sends a mail.
        let txn = auth.transaction();
        let Some(user) = user_repo::lock_by_id(&txn, candidate.id).await? else {
            return Ok(RegisterActivationResendOutcome::EmailNotFound);
        };
        let user = user.into_row();
        if !user.status.is_active() {
            return Ok(RegisterActivationResendOutcome::AccountDisabled);
        }
        if is_email_verified(&user) {
            return Ok(RegisterActivationResendOutcome::AlreadyActive);
        }
        if crate::config::local_email_policy::LocalEmailPolicy::from_runtime_config(
            state.runtime_config(),
        )
        .check(&user.email)
        .is_err()
        {
            return Ok(RegisterActivationResendOutcome::EmailPolicyRejected);
        }
        let account = auth.account_locked(AccountId::new(user.id));
        if !issue_activation_link(state, account, &user).await? {
            return Ok(RegisterActivationResendOutcome::Cooldown);
        }
        Ok(RegisterActivationResendOutcome::Sent(AuthUserInfo::from(
            user,
        )))
    })
    .await
}

/// Issues the activation link of `user` (whose row `account` holds) and queues its mail, under
/// the account's resend cooldown; `false` when the cooldown is running and nothing was sent.
/// Registration calls it in the transaction that created the account.
pub(in crate::services::auth::local) async fn issue_activation_link<S>(
    state: &S,
    account: AuthTxn<'_, Account>,
    user: &user::Model,
) -> Result<bool>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let lifetime = link_lifetime(policy.register_activation_ttl_secs)?;
    let period = cooldown_period(policy.resend_cooldown_secs)?;
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let stores = state.forge_stores();
    let subject = VerificationSubject::account_of(&account)?;
    let cooling = account.advance::<Cooldown>();
    let decision = stores
        .verification_cooldowns
        .try_start_in(
            &cooling,
            &REGISTER_ACTIVATION,
            &[CooldownSubject::Subject(&subject)],
            period,
        )
        .await?;
    if let CooldownDecision::CoolingDown { .. } = decision {
        return Ok(false);
    }
    let token = cooling.advance::<Token>();
    let txn = token.transaction();
    let target = VerificationTarget::new(user.email.clone())?;
    let issued = stores
        .verification_tokens
        .issue_link_in(
            &token,
            &REGISTER_ACTIVATION,
            &subject,
            Some(&target),
            lifetime,
        )
        .await?;
    enqueue(
        state,
        &txn,
        &user.email,
        Some(&user.username),
        MailTemplatePayload::register_activation(
            &user.username,
            issued.secret().expose(),
            &site_name,
        ),
    )
    .await?;
    Ok(true)
}
