//! Contact verification flows: email change, password reset, register activation.

use super::shared::{
    AuthUserInfo, auth_user_info, email_already_exists_error, ensure_email_available,
    hash_password_with_runtime, is_email_verified, store_password_hash_in_connection,
    validate_password,
};
use aster_forge_db::transaction::InTransaction;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{contact_verification_token_repo, user_repo};
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::runtime::{
    DatabaseRuntimeState, PermissionRegistryRuntimeState, RuntimeConfigRuntimeState,
};
use crate::services::mail;
use crate::services::mail::outbox::enqueue;
use crate::services::mail::template::MailTemplatePayload;
use aster_forge_crypto::sha256_hex;
use aster_forge_utils::numbers::u64_to_i64;
use aster_forge_validation::email::NormalizedEmail;
use aster_yggdrasil_model::entities::{contact_verification_token, user};
use aster_yggdrasil_model::types::{auth::VerificationChannel, auth::VerificationPurpose};
use chrono::{DateTime, Duration, Utc};
use sea_orm::{ActiveValue::Set, ConnectionTrait};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Result of consuming a contact verification link.
pub struct ContactVerificationConfirmResult {
    /// Purpose the consumed token was issued for (register activation or
    /// contact change).
    pub purpose: VerificationPurpose,
    /// Account the token was issued to.
    pub user_id: i64,
    /// Address the token targets (current or pending email).
    pub target: String,
}

async fn password_reset_request_allowed<S, C>(
    state: &S,
    db: &C,
    now: DateTime<Utc>,
    user_id: i64,
) -> Result<bool>
where
    S: RuntimeConfigRuntimeState,
    C: ConnectionTrait,
{
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let Some(latest) = contact_verification_token_repo::find_latest_active_for_user(
        db,
        now,
        user_id,
        VerificationChannel::Email,
        VerificationPurpose::PasswordReset,
    )
    .await?
    else {
        return Ok(true);
    };
    let cooldown = Duration::seconds(u64_to_i64(
        policy.password_reset_request_cooldown_secs,
        "password reset request cooldown",
    )?);
    Ok(latest.created_at + cooldown <= now)
}

#[derive(Debug, Clone)]
/// Internal result of a password reset request; the route layer replies
/// identically regardless of whether the account exists (anti-enumeration).
pub struct PasswordResetRequestResult {
    /// Account info for audit logging when a reset email was sent (or the
    /// request hit the resend cooldown); `None` when the address is unknown,
    /// the account is ineligible, and no email went out.
    pub user: Option<AuthUserInfo>,
}

/// Starts an email change: validates and reserves the new address
/// (`pending_email`), issues a contact-change token for it, and enqueues the
/// confirmation email. The address only becomes the account email after
/// confirmation.
pub async fn request_email_change<S>(
    state: &S,
    user_id: i64,
    new_email: &str,
) -> Result<AuthUserInfo>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let normalized_email = NormalizedEmail::parse(new_email)?.into_string();
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let user = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Every eligibility decision reads the locked row: an unlocked
        // pre-transaction snapshot would let a concurrent email change,
        // verification or cooldown-resetting issuance slip in between the
        // check and the token replacement (two mails, stale target).
        let existing = lock_active_user(txn, user_id).await?;
        // Read after the account lock: the time decides the resend cooldown and dates the claim.
        let now = state.clock().now(&existing)?;
        if !is_email_verified(&existing) {
            return Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthPendingActivation,
                "account must be activated before changing email",
            ));
        }
        if existing.email == normalized_email {
            return Err(AsterError::validation_error(
                "new email must be different from current email",
            ));
        }
        crate::config::local_email_policy::LocalEmailPolicy::from_runtime_config(
            state.runtime_config(),
        )
        .check(&normalized_email)?;
        ensure_email_available(txn, &normalized_email, Some(existing.id)).await?;
        if existing.pending_email.as_deref() == Some(normalized_email.as_str())
            && !resend_cooldown_allowed(
                state,
                txn,
                now,
                existing.id,
                VerificationPurpose::ContactChange,
            )
            .await?
        {
            return Err(AsterError::rate_limited(
                "please wait before resending verification email",
            ));
        }
        // Targeted update: only the pending-email fields change; writing
        // the row back from a snapshot would revert concurrent admin
        // changes (ban/disable/password).
        //
        // Two users racing the same new address: the loser hits the
        // idx_users_pending_email unique index after both passed the
        // availability check above.
        user::Entity::update_many()
            .col_expr(
                user::Column::PendingEmail,
                sea_orm::sea_query::Expr::value(Some(normalized_email.clone())),
            )
            .col_expr(
                user::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(Some(now)),
            )
            .filter(user::Column::Id.eq(existing.id))
            .exec(txn)
            .await
            .map_err(map_pending_email_claim_error)?;
        // Re-read so the response carries the new pending_email.
        let updated = user_repo::find_by_id(txn, existing.id).await?;
        let token = issue_contact_verification_token(
            txn,
            state.clock(),
            updated.id,
            VerificationPurpose::ContactChange,
            &normalized_email,
            policy.contact_change_ttl_secs,
        )
        .await?;
        // The tail expression is a concrete `Result`: it anchors the
        // closure's inferred error type (same shape as AsterDrive).
        enqueue(
            state,
            txn,
            &normalized_email,
            Some(&updated.username),
            MailTemplatePayload::contact_change_confirmation(&updated.username, &token, &site_name),
        )
        .await
        .map(|_| updated)
    })
    .await?;
    auth_user_info(state, user).await
}

/// Re-enqueues the confirmation email for an in-flight email change. Returns
/// `None` (without sending) when the resend cooldown has not elapsed.
pub async fn resend_email_change<S>(state: &S, user_id: i64) -> Result<Option<AuthUserInfo>>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let sent = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // The pending address is read from the locked row, never from an
        // earlier snapshot: a concurrent change to a newer address would
        // otherwise have its token deleted and replaced by one for the
        // stale address.
        let user = lock_active_user(txn, user_id).await?;
        // Read after the account lock: the time decides the resend cooldown.
        let now = state.clock().now(&user)?;
        let user = user.into_row();
        let pending_email = user
            .pending_email
            .clone()
            .ok_or_else(|| AsterError::validation_error("no pending email change request"))?;
        if !is_email_verified(&user) {
            return Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthPendingActivation,
                "account must be activated before changing email",
            ));
        }
        // Same allowlist + blocklist policy as submit and confirm, so a
        // resend never mails a link the confirmation step would reject.
        crate::config::local_email_policy::LocalEmailPolicy::from_runtime_config(
            state.runtime_config(),
        )
        .check(&pending_email)?;
        ensure_email_available(txn, &pending_email, Some(user.id)).await?;
        if !resend_cooldown_allowed(state, txn, now, user.id, VerificationPurpose::ContactChange)
            .await?
        {
            return Ok(None);
        }
        let token = issue_contact_verification_token(
            txn,
            state.clock(),
            user.id,
            VerificationPurpose::ContactChange,
            &pending_email,
            policy.contact_change_ttl_secs,
        )
        .await?;
        enqueue(
            state,
            txn,
            &pending_email,
            Some(&user.username),
            MailTemplatePayload::contact_change_confirmation(&user.username, &token, &site_name),
        )
        .await
        .map(|_| Some(user))
    })
    .await?;
    match sent {
        Some(user) => auth_user_info(state, user).await.map(Some),
        None => Ok(None),
    }
}

/// Emails a password reset link when the address belongs to an active,
/// verified account; honors the password reset request cooldown. Callers must
/// present a uniform response so account existence is not revealed.
pub async fn request_password_reset<S>(state: &S, email: &str) -> Result<PasswordResetRequestResult>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let normalized_email = NormalizedEmail::parse(email)?.into_string();
    let Some(candidate) = user_repo::find_by_email(state.writer_db(), &normalized_email).await?
    else {
        return Ok(PasswordResetRequestResult { user: None });
    };
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    // `None`: ineligible, nothing sent. `Some`: a reset email was queued or
    // the request hit the cooldown; both are audited the same way.
    let eligible = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Eligibility and cooldown are decided on the locked row so two
        // concurrent requests cannot both pass the cooldown and send two
        // mails, and a concurrent email change cannot redirect the link to
        // an address the account no longer owns.
        let Some(user) = user_repo::lock_by_id(txn, candidate.id).await? else {
            return Ok(None);
        };
        // Read after the account lock: the time decides the request cooldown.
        let now = state.clock().now(&user)?;
        let user = user.into_row();
        if !user.status.is_active() || !is_email_verified(&user) || user.email != normalized_email {
            return Ok(None);
        }
        if !password_reset_request_allowed(state, txn, now, user.id).await? {
            return Ok(Some(user));
        }
        let token = issue_contact_verification_token(
            txn,
            state.clock(),
            user.id,
            VerificationPurpose::PasswordReset,
            &user.email,
            policy.password_reset_ttl_secs,
        )
        .await?;
        enqueue(
            state,
            txn,
            &user.email,
            Some(&user.username),
            MailTemplatePayload::password_reset(&user.username, &token, &site_name),
        )
        .await
        .map(|_| Some(user))
    })
    .await?;
    let user = match eligible {
        Some(user) => Some(auth_user_info(state, user).await?),
        None => None,
    };
    Ok(PasswordResetRequestResult { user })
}

/// Consumes a single-use password reset token, sets the new password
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
    let token_hash = sha256_hex(token.as_bytes());
    let record =
        contact_verification_token_repo::find_by_token_hash(state.writer_db(), &token_hash)
            .await?
            .ok_or_else(|| {
                AsterError::contact_verification_invalid("password reset link is invalid")
            })?;
    if record.purpose != VerificationPurpose::PasswordReset {
        return Err(AsterError::contact_verification_invalid(
            "password reset link is invalid",
        ));
    }
    if record.consumed_at.is_some() {
        return Err(AsterError::contact_verification_invalid(
            "password reset link has already been used",
        ));
    }
    // An early answer only: the expiry is checked again after the account lock below.
    if record.expires_at <= crate::runtime::clock::read_time(state.clock())? {
        return Err(AsterError::contact_verification_expired(
            "password reset link has expired",
        ));
    }

    // Hash before the transaction: Argon2 must not run while the user-row
    // lock below is held.
    let new_hash = hash_password_with_runtime(state, new_password).await?;
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    let updated = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Locked read: this transaction writes the user row, so the reset
        // decision serializes against concurrent admin writes and other
        // confirmations instead of stacking a stale snapshot on top.
        let existing_user = user_repo::lock_by_id(txn, record.user_id)
            .await?
            .ok_or_else(|| AsterError::contact_verification_invalid("account no longer exists"))?;
        // Read after the account lock: the time decides the expiry and dates the reset.
        let now = state.clock().now(&existing_user)?;
        if !existing_user.status.is_active() {
            return Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthUserDisabled,
                "user is disabled",
            ));
        }
        if !is_email_verified(&existing_user) || existing_user.email != record.target {
            return Err(AsterError::contact_verification_invalid(
                "password reset request no longer exists",
            ));
        }
        // Re-check the expiry after the user-row lock: the wait for the
        // lock can outlive the token, and the consume CAS only guards
        // consumption, not validity.
        if record.expires_at <= now {
            return Err(AsterError::contact_verification_expired(
                "password reset link has expired",
            ));
        }
        if !contact_verification_token_repo::mark_consumed_if_unused(
            txn,
            now,
            record.id,
        )
        .await?
        {
            return Err(AsterError::contact_verification_invalid(
                "password reset link has already been used",
            ));
        }
        store_password_hash_in_connection(txn, now, existing_user.id, new_hash)
            .await?;
        // Re-read so the response carries the post-write
        // must_change_password=false.
        let updated = user_repo::find_by_id(txn, existing_user.id).await?;
        enqueue(
            state,
            txn,
            &updated.email,
            Some(&updated.username),
            MailTemplatePayload::password_reset_notice(&updated.username, &site_name),
        )
        .await
        .map(|_| updated)
    })
    .await?;
    auth_user_info(state, updated).await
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
    /// A token was issued recently; the resend cooldown has not elapsed.
    Cooldown,
    /// The account email is rejected by the local email policy.
    EmailPolicyRejected,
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
    let Some(candidate) = user_repo::find_by_identifier(state.writer_db(), identifier).await?
    else {
        return Ok(RegisterActivationResendOutcome::EmailNotFound);
    };

    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let site_name = crate::config::branding::title_or_default(state.runtime_config());
    aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Decided on the locked row: concurrent resends serialize here, so
        // only the first one passes the cooldown and sends a mail.
        let Some(user) = user_repo::lock_by_id(txn, candidate.id).await? else {
            return Ok(RegisterActivationResendOutcome::EmailNotFound);
        };
        // Read after the account lock: the time decides the resend cooldown.
        let now = state.clock().now(&user)?;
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
        if !resend_cooldown_allowed(
            state,
            txn,
            now,
            user.id,
            VerificationPurpose::RegisterActivation,
        )
            .await?
        {
            return Ok(RegisterActivationResendOutcome::Cooldown);
        }
        let token = issue_contact_verification_token(
            txn,
            state.clock(),
            user.id,
            VerificationPurpose::RegisterActivation,
            &user.email,
            policy.register_activation_ttl_secs,
        )
        .await?;
        enqueue(
            state,
            txn,
            &user.email,
            Some(&user.username),
            MailTemplatePayload::register_activation(&user.username, &token, &site_name),
        )
        .await
        .map(|_| RegisterActivationResendOutcome::Sent(AuthUserInfo::from(user)))
    })
    .await
}

/// Consumes a single-use contact verification token. Register activation
/// marks the account email verified; contact change promotes the pending
/// email to the account email (and notifies the old address). Password-reset
/// tokens are rejected here; they go through [`confirm_password_reset`].
pub async fn confirm_contact_verification<S>(
    state: &S,
    token: &str,
) -> Result<ContactVerificationConfirmResult>
where
    S: DatabaseRuntimeState + PermissionRegistryRuntimeState + RuntimeConfigRuntimeState,
{
    let token_hash = sha256_hex(token.as_bytes());
    let record =
        contact_verification_token_repo::find_by_token_hash(state.writer_db(), &token_hash)
            .await?
            .ok_or_else(|| {
                AsterError::contact_verification_invalid("contact verification link is invalid")
            })?;
    if record.consumed_at.is_some() {
        return Err(AsterError::contact_verification_invalid(
            "contact verification link has already been used",
        ));
    }
    // An early answer only: the expiry is checked again after the account lock below.
    if record.expires_at <= crate::runtime::clock::read_time(state.clock())? {
        return Err(AsterError::contact_verification_expired(
            "contact verification link has expired",
        ));
    }
    let target = record.target.clone();
    let purpose = record.purpose;
    let user_id = record.user_id;
    aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        // Locked read: both confirmation branches write the user row, so
        // the decision serializes against concurrent admin writes and the
        // other confirmation flow instead of stacking stale snapshots
        // (which would silently revert a concurrent email change).
        let user = user_repo::lock_by_id(txn, user_id)
            .await?
            .ok_or_else(|| AsterError::contact_verification_invalid("account no longer exists"))?;
        // Read after the account lock: the time decides the expiry and dates the confirmation.
        let now = state.clock().now(&user)?;
        if !user.status.is_active() {
            return Err(AsterError::auth_forbidden_code(
                AsterErrorCode::AuthUserDisabled,
                "user is disabled",
            ));
        }
        if purpose == VerificationPurpose::PasswordReset {
            return Err(AsterError::contact_verification_invalid(
                "password reset token cannot be confirmed from this endpoint",
            ));
        }
        // Re-check the expiry after the user-row lock: the wait for the
        // lock can outlive the token, and the consume CAS only guards
        // double-consumption, not validity.
        if record.expires_at <= now {
            return Err(AsterError::contact_verification_expired(
                "contact verification link has expired",
            ));
        }
        if !contact_verification_token_repo::mark_consumed_if_unused(
            txn,
            now,
            record.id,
        )
        .await?
        {
            return Err(AsterError::contact_verification_invalid(
                "contact verification link has already been used",
            ));
        }
        match purpose {
            VerificationPurpose::RegisterActivation => {
                if user.email != target {
                    return Err(AsterError::contact_verification_invalid(
                        "contact verification target mismatch",
                    ));
                }
                if user.email_verified_at.is_none() {
                    // Targeted update: only the verification stamp changes.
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
                        .exec(txn)
                        .await
                        .map_aster_err(AsterError::database_operation)?;
                }
            }
            VerificationPurpose::ContactChange => {
                if user.email != target && user.pending_email.as_deref() != Some(target.as_str()) {
                    return Err(AsterError::contact_verification_invalid(
                        "contact change request no longer exists",
                    ));
                }
                // Policy is re-checked at confirmation time, not just at
                // request time: a domain blocklisted between the request and
                // the click must not land as the account email
                // ("never grandfather a block", AsterDrive's rule).
                crate::config::local_email_policy::LocalEmailPolicy::from_runtime_config(
                    state.runtime_config(),
                )
                .check(&target)?;
                ensure_email_available(txn, &target, Some(user.id)).await?;
                if user.email != target {
                    let previous_email = user.email.clone();
                    let username = user.username.clone();
                    let site_name =
                        crate::config::branding::title_or_default(state.runtime_config());
                    // Targeted update: only the contact fields change; a
                    // full-row write-back would revert concurrent admin
                    // changes (role/status/password).
                    user::Entity::update_many()
                        .col_expr(
                            user::Column::Email,
                            sea_orm::sea_query::Expr::value(target.clone()),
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
                        .exec(txn)
                        .await
                        .map_aster_err(AsterError::database_operation)?;
                    enqueue(
                        state,
                        txn,
                        &previous_email,
                        Some(&username),
                        MailTemplatePayload::contact_change_notice(
                            &username,
                            &previous_email,
                            &target,
                            &site_name,
                        ),
                    )
                    .await?;
                }
            }
            VerificationPurpose::PasswordReset => {
                return Err(AsterError::contact_verification_invalid(
                    "password reset token cannot be confirmed from this endpoint",
                ));
            }
        }
        // A no-op success: the branch above already wrote the row (or
        // needed no write). The typed binding anchors the closure's error
        // type to AsterError instead of leaving it to inference from an
        // untyped `Ok(())` tail (same shape as AsterDrive).
        let completed: Result<()> = Ok(());
        completed
    })
    .await?;

    Ok(ContactVerificationConfirmResult {
        purpose,
        user_id,
        target,
    })
}

/// Deletes consumed and expired contact verification tokens. Returns the
/// number of rows removed; intended for the cleanup task.
pub async fn cleanup_expired_contact_verification_tokens<S: DatabaseRuntimeState>(
    state: &S,
) -> Result<u64> {
    contact_verification_token_repo::delete_expired(
        state.writer_db(),
        crate::runtime::clock::cleanup_time(state.clock(), "a contact verification transaction")?,
    )
    .await
}

/// Cooldown gate for re-issuing a contact verification token. The purpose
/// must match the flow that issued the token: the email-change paths query
/// `ContactChange`, the activation path queries `RegisterActivation`
/// (querying a different purpose silently disables the cooldown, because a
/// consumed activation token never blocks a contact change).
async fn resend_cooldown_allowed<S, C>(
    state: &S,
    db: &C,
    now: DateTime<Utc>,
    user_id: i64,
    purpose: VerificationPurpose,
) -> Result<bool>
where
    S: RuntimeConfigRuntimeState,
    C: ConnectionTrait,
{
    let policy = crate::config::auth_runtime::RuntimeContactVerificationPolicy::from_runtime_config(
        state.runtime_config(),
    );
    let Some(latest) = contact_verification_token_repo::find_latest_active_for_user(
        db,
        now,
        user_id,
        VerificationChannel::Email,
        purpose,
    )
    .await?
    else {
        return Ok(true);
    };
    let cooldown = Duration::seconds(u64_to_i64(
        policy.resend_cooldown_secs,
        "contact verification resend cooldown",
    )?);
    Ok(latest.created_at + cooldown <= now)
}

/// Locks the user row inside the caller's transaction and requires an active
/// account. Missing and inactive accounts both report `AuthUserDisabled`.
/// Maps a failed pending-email claim. The claim updates only
/// `pending_email` and `updated_at`, so the only unique index it can violate is
/// `idx_users_pending_email`: another account claimed the address between the
/// availability check and this write. The loser gets the same response
/// [`ensure_email_available`] returns, so winning or losing the race reveals
/// nothing beyond what the availability check already does. Every other
/// failure keeps its database classification.
fn map_pending_email_claim_error(error: sea_orm::DbErr) -> AsterError {
    let error = AsterError::from(error);
    if error.database_error_kind() == Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint) {
        return email_already_exists_error();
    }
    error
}

async fn lock_active_user<C: InTransaction>(
    txn: &C,
    user_id: i64,
) -> Result<aster_forge_db::lock::Locked<'_, user::Model>> {
    user_repo::lock_by_id(txn, user_id)
        .await?
        .filter(|locked| locked.status.is_active())
        .ok_or_else(|| {
            AsterError::auth_forbidden_code(AsterErrorCode::AuthUserDisabled, "user is disabled")
        })
}

pub(super) async fn issue_contact_verification_token<C: InTransaction>(
    db: &C,
    clock: &crate::runtime::clock::Clock,
    user_id: i64,
    purpose: VerificationPurpose,
    target: &str,
    ttl_secs: u64,
) -> Result<String> {
    // Lock the user row FIRST (inside the caller's transaction): the insert
    // below takes a foreign-key share lock on it, and taking it up front
    // keeps the same user-row -> token-row order the confirmation flow
    // uses, so an issuance racing a confirmation cannot deadlock.
    let user = user_repo::lock_by_id(db, user_id)
        .await?
        .ok_or_else(|| AsterError::record_not_found(format!("user #{user_id}")))?;
    // Timestamps are taken after the lock: the wait can be long, and a
    // pre-lock reading would backdate `created_at` (shortening the cooldown)
    // and `expires_at`.
    let now = clock.now(&user)?;
    let token = mail::sender::build_verification_token();
    let token_hash = sha256_hex(token.as_bytes());
    contact_verification_token_repo::delete_active_for_user(
        db,
        user_id,
        VerificationChannel::Email,
        purpose,
    )
    .await?;
    contact_verification_token_repo::create(
        db,
        contact_verification_token::ActiveModel {
            user_id: Set(user_id),
            channel: Set(VerificationChannel::Email),
            purpose: Set(purpose),
            target: Set(target.to_string()),
            token_hash: Set(token_hash),
            expires_at: Set(
                now + Duration::seconds(u64_to_i64(ttl_secs, "contact verification ttl")?)
            ),
            consumed_at: Set(None),
            created_at: Set(now),
            ..Default::default()
        },
    )
    .await?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::map_pending_email_claim_error;
    use crate::api::error_code::AsterErrorCode;
    use crate::db::repository::user_repo;
    use crate::runtime::test_support::memory_database;
    use actix_web::http::StatusCode;
    use aster_forge_utils::time::{Clock, SystemClock};
    use aster_yggdrasil_model::entities::{contact_verification_token, user};
    use aster_yggdrasil_model::types::auth::{VerificationChannel, VerificationPurpose};
    use aster_yggdrasil_model::types::user::UserRole;
    use chrono::Duration;
    use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};

    async fn claim_pending_email(
        db: &sea_orm::DatabaseConnection,
        user_id: i64,
        email: &str,
    ) -> std::result::Result<sea_orm::UpdateResult, sea_orm::DbErr> {
        user::Entity::update_many()
            .col_expr(
                user::Column::PendingEmail,
                sea_orm::sea_query::Expr::value(Some(email.to_string())),
            )
            .filter(user::Column::Id.eq(user_id))
            .exec(db)
            .await
    }

    #[tokio::test]
    async fn pending_email_unique_violation_maps_to_email_exists() {
        let db = memory_database().await.db;
        let first = user_repo::create(
            &db,
            SystemClock.now(),
            "claim-a",
            "a@example.test",
            "hash",
            UserRole::User,
        )
        .await
        .unwrap();
        let second = user_repo::create(
            &db,
            SystemClock.now(),
            "claim-b",
            "b@example.test",
            "hash",
            UserRole::User,
        )
        .await
        .unwrap();
        claim_pending_email(&db, first.id, "taken@example.test")
            .await
            .expect("first claim should succeed");
        let db_error = claim_pending_email(&db, second.id, "taken@example.test")
            .await
            .expect_err("second claim of the same pending email must hit the unique index");

        let error = map_pending_email_claim_error(db_error);
        assert_eq!(error.api_error_code(), AsterErrorCode::AuthEmailExists);
        assert_eq!(error.status_code(), StatusCode::BAD_REQUEST);
        // Same response as the availability pre-check: the race path must not
        // be distinguishable from the ordinary conflict.
        assert_eq!(
            error.message(),
            super::email_already_exists_error().message()
        );
    }

    #[tokio::test]
    async fn non_unique_constraint_failures_are_not_reported_as_email_exists() {
        let db = memory_database().await.db;
        let now = SystemClock.now();
        let db_error = contact_verification_token::ActiveModel {
            user_id: Set(i64::MAX),
            channel: Set(VerificationChannel::Email),
            purpose: Set(VerificationPurpose::ContactChange),
            target: Set("orphan@example.test".to_string()),
            token_hash: Set("unique-orphan-token-hash".to_string()),
            expires_at: Set(now + Duration::hours(1)),
            consumed_at: Set(None),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(&db)
        .await
        .expect_err("orphan token insert must violate the user foreign key");

        let error = map_pending_email_claim_error(db_error);
        assert_eq!(
            error.database_error_kind(),
            Some(aster_forge_db::DatabaseErrorKind::ForeignKeyConstraint)
        );
        assert_eq!(error.api_error_code(), AsterErrorCode::DatabaseError);
        assert_eq!(error.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn unclassified_failures_mentioning_unique_stay_internal() {
        for message in [
            "UNIQUE constraint failed: users.pending_email",
            "duplicate key value violates unique constraint \"idx_users_pending_email\"",
            "connection reset",
        ] {
            let error = map_pending_email_claim_error(sea_orm::DbErr::Custom(message.to_string()));
            assert_eq!(error.database_error_kind(), None, "{message}");
            assert_eq!(
                error.api_error_code(),
                AsterErrorCode::DatabaseError,
                "{message}"
            );
            assert_eq!(
                error.status_code(),
                StatusCode::INTERNAL_SERVER_ERROR,
                "{message}"
            );
        }
    }

    #[tokio::test]
    async fn closed_connection_failure_stays_internal() {
        let db = memory_database().await.db;
        db.clone()
            .close()
            .await
            .expect("test database should close");
        let db_error = claim_pending_email(&db, 1, "closed@example.test")
            .await
            .expect_err("claim on a closed pool must fail");
        let error = map_pending_email_claim_error(db_error);
        assert_ne!(error.api_error_code(), AsterErrorCode::AuthEmailExists);
        assert_eq!(error.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
