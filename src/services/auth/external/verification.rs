use chrono::Duration;
use sea_orm::ActiveValue::Set;

use crate::api::api_error_code::ApiErrorCode;
use crate::config::auth_runtime::{RuntimeAuthPolicy, RuntimeContactVerificationPolicy};
use crate::config::branding;
use crate::db::repository::{
    external_auth_email_verification_flow_repo, external_auth_provider_repo, user_repo,
};
use crate::errors::{AsterError, Result, auth_forbidden_with_code};
use crate::runtime::SharedRuntimeState;
use crate::services::mail::{outbox, sender, template::MailTemplatePayload};
use aster_forge_utils::numbers::u64_to_i64;
use aster_yggdrasil_model::entities::{
    external_auth_email_verification_flow, external_auth_provider,
};

use super::binding::{RecoveryBrowserProof, RecoveryBrowserProofs, ensure_initiating_browser};
use super::normalize::{
    email_domain_allowed, normalize_email_for_external_auth, normalize_flow_token,
};
use super::resolution::{
    ExternalAuthUserClaims, claims_with_verified_local_email,
    provision_external_auth_user_with_verified_email,
};
use super::{
    EMAIL_VERIFICATION_FLOW_TTL_SECS, ExternalAuthEmailVerificationConfirmOutcome,
    ExternalAuthEmailVerificationConfirmResult, ExternalAuthEmailVerificationConfirmed,
    ExternalAuthEmailVerificationStartRequest, ExternalAuthEmailVerificationStartResponse,
    ExternalAuthPrimaryLogin, PendingExternalAuthEmailVerification,
};
use aster_forge_crypto::TokenHash;

fn new_flow_token() -> String {
    format!("oev_{}", aster_forge_utils::id::new_short_token())
}

fn format_mail_duration_seconds(total_secs: i64) -> String {
    let total_secs = total_secs.max(1);
    let (value, unit) = if total_secs >= 86_400 && total_secs % 86_400 == 0 {
        (total_secs / 86_400, "day")
    } else if total_secs >= 3_600 && total_secs % 3_600 == 0 {
        (total_secs / 3_600, "hour")
    } else if total_secs >= 60 {
        ((total_secs + 59) / 60, "minute")
    } else {
        (total_secs, "second")
    };
    let suffix = if value == 1 { "" } else { "s" };
    format!("{value} {unit}{suffix}")
}

pub(super) async fn create_pending_email_verification_flow(
    state: &impl SharedRuntimeState,
    provider: &external_auth_provider::Model,
    claims: &ExternalAuthUserClaims,
    return_path: Option<String>,
) -> Result<PendingExternalAuthEmailVerification> {
    let flow_token = new_flow_token();
    let browser_proof = RecoveryBrowserProof::generate();
    let now = crate::runtime::clock::unlocked_write_time(state.clock())?;
    let ttl = u64_to_i64(
        EMAIL_VERIFICATION_FLOW_TTL_SECS,
        "external auth email verification flow ttl",
    )?;
    external_auth_email_verification_flow_repo::create(
        state.writer_db(),
        external_auth_email_verification_flow::ActiveModel {
            provider_id: Set(provider.id),
            identity_namespace: Set(claims.identity_namespace.clone()),
            subject: Set(claims.subject.clone()),
            target_email: Set(None),
            display_name_snapshot: Set(claims.display_name.clone()),
            preferred_username_snapshot: Set(claims.preferred_username.clone()),
            return_path: Set(return_path.clone()),
            flow_token_hash: Set(TokenHash::of(&flow_token).into()),
            browser_binding_hash: Set(Some(browser_proof.hash().into())),
            verification_token_hash: Set(None),
            email_requested_at: Set(None),
            created_at: Set(now),
            expires_at: Set(now + Duration::seconds(ttl)),
            consumed_at: Set(None),
            ..Default::default()
        },
    )
    .await?;

    Ok(PendingExternalAuthEmailVerification {
        flow_token,
        browser_proof,
        return_path: return_path.unwrap_or_else(super::normalize::default_return_path),
    })
}

fn verification_email_sent() -> ExternalAuthEmailVerificationStartResponse {
    ExternalAuthEmailVerificationStartResponse {
        message: "external auth email verification email sent".to_string(),
    }
}

/// Attaches an email address to a pending external auth verification flow
/// and enqueues the verification email. The flow can only request one email;
/// repeat calls fail.
///
/// The request must come from the browser that started the flow. The answer
/// is the same for every well-formed address the provider's domain policy
/// allows: whether an account exists, is disabled or unverified, and whether
/// registration is open are decided at confirm, so start reveals nothing about
/// the address. Mail volume is bounded twice: an identity that requested a
/// mail within the resend cooldown is refused, and an address that was sent
/// one within the cooldown is skipped silently (same answer, no mail).
pub async fn start_email_verification(
    state: &impl SharedRuntimeState,
    input: ExternalAuthEmailVerificationStartRequest,
    browser_proof: Option<&RecoveryBrowserProof>,
) -> Result<ExternalAuthEmailVerificationStartResponse> {
    let flow_token = normalize_flow_token(&input.flow_token)?;
    let email = normalize_email_for_external_auth(&input.email)?;
    // The flow's request is a compare-and-swap on its unused state.
    let now = crate::runtime::clock::consumption_time(
        state.clock(),
        "a concurrent request on this flow",
    )?;
    let flow = external_auth_email_verification_flow_repo::find_active_by_flow_token_hash(
        state.writer_db(),
        TokenHash::of(&flow_token).as_str(),
        now,
    )
    .await?
    .ok_or_else(|| {
        AsterError::contact_verification_invalid("external auth email verification flow is invalid")
    })?;
    ensure_initiating_browser(&flow, browser_proof)?;
    if flow.verification_token_hash.is_some() {
        return Err(AsterError::contact_verification_invalid(
            "external auth email verification request has already been started",
        ));
    }

    let provider =
        external_auth_provider_repo::find_by_id(state.writer_db(), flow.provider_id).await?;
    if !provider.enabled {
        return Err(AsterError::auth_forbidden(
            "external auth provider is disabled",
        ));
    }
    if !email_domain_allowed(&provider, &email)? {
        return Err(AsterError::auth_forbidden(
            "external auth email domain is not allowed for this provider",
        ));
    }

    let cooldown = Duration::seconds(u64_to_i64(
        RuntimeContactVerificationPolicy::from_runtime_config(state.runtime_config())
            .resend_cooldown_secs,
        "external auth verification mail cooldown",
    )?);
    let since = now - cooldown;
    // The identity is the requester's own, so refusing it openly reveals nothing.
    if external_auth_email_verification_flow_repo::mail_requested_for_identity_since(
        state.writer_db(),
        &flow,
        since,
    )
    .await?
    {
        return Err(AsterError::rate_limited(
            "please wait before requesting another verification email",
        ));
    }
    // The address may be someone else's: skip the mail but answer as if it went out.
    if external_auth_email_verification_flow_repo::mail_requested_for_target_since(
        state.writer_db(),
        &email,
        since,
    )
    .await?
    {
        tracing::debug!(
            flow_id = flow.id,
            "external auth verification mail skipped by the per-address cooldown"
        );
        return Ok(verification_email_sent());
    }

    let verification_token = sender::build_verification_token();
    let verification_token_hash = TokenHash::of(&verification_token);
    let provider_name = provider.display_name.clone();
    let site_name = branding::title_or_default(state.runtime_config());
    let expires_in = format_mail_duration_seconds((flow.expires_at - now).num_seconds());
    let txn = aster_forge_db::transaction::begin(state.writer_db()).await?;
    let result = async {
        external_auth_email_verification_flow_repo::update_email_request(
            &txn,
            flow,
            &email,
            verification_token_hash.as_str(),
            now,
        )
        .await?
        .then_some(())
        .ok_or_else(|| {
            AsterError::contact_verification_invalid(
                "external auth email verification request has already been started",
            )
        })?;
        outbox::enqueue(
            state,
            &txn,
            &email,
            None,
            MailTemplatePayload::external_auth_email_verification(
                &email,
                &verification_token,
                &provider_name,
                &site_name,
                &expires_in,
            ),
        )
        .await?;
        Ok(())
    }
    .await;

    match result {
        Ok(()) => {
            aster_forge_db::transaction::commit(txn).await?;
            Ok(verification_email_sent())
        }
        Err(error) => Err(error),
    }
}

/// Confirms the emailed verification token from the browser that started the
/// flow: one of `browser_proofs` must match the binding of the flow the token
/// names, whatever flow token its cookie was named after.
///
/// When the address has no account, the flow is consumed exactly once inside
/// the transaction that provisions the account and links the identity.
///
/// When the address belongs to an existing account, nothing is linked: proving
/// the mailbox is not proving the account. The flow gets a fresh flow token
/// (the old one is spent with the cookie named after it) and stays pending
/// until the account owner completes password link with it, which commits the
/// link together with that sign-in.
pub async fn confirm_email_verification(
    state: &impl SharedRuntimeState,
    token: &str,
    browser_proofs: &RecoveryBrowserProofs,
) -> Result<ExternalAuthEmailVerificationConfirmed> {
    let token = token.trim();
    if token.is_empty() {
        return Err(AsterError::contact_verification_invalid(
            "external auth email verification token is missing",
        ));
    }
    // The consumption below is a compare-and-swap on the flow's unused state.
    let now = crate::runtime::clock::consumption_time(
        state.clock(),
        "a concurrent consumption of this verification flow",
    )?;
    let flow = external_auth_email_verification_flow_repo::find_active_by_verification_token_hash(
        state.writer_db(),
        TokenHash::of(token).as_str(),
        now,
    )
    .await?
    .ok_or_else(|| {
        AsterError::contact_verification_invalid("external auth email verification link is invalid")
    })?;
    // The cookie that carried the proof is spent, whichever flow token it was named after.
    let (spent_binding_key, browser_proof) = browser_proofs.require_for(&flow)?;
    let spent_binding_key = spent_binding_key.to_string();
    let email = flow.target_email.clone().ok_or_else(|| {
        AsterError::contact_verification_invalid(
            "external auth email verification target is missing",
        )
    })?;
    let provider =
        external_auth_provider_repo::find_by_id(state.writer_db(), flow.provider_id).await?;
    if !provider.enabled {
        return Err(AsterError::auth_forbidden(
            "external auth provider is disabled",
        ));
    }
    // The domain policy may have changed since start; check it before anything moves on.
    if !email_domain_allowed(&provider, &email)? {
        return Err(AsterError::auth_forbidden(
            "external auth email domain is not allowed for this provider",
        ));
    }

    if let Some(user) = user_repo::find_by_email(state.writer_db(), &email).await? {
        if !user.status.is_active() || user.email_verified_at.is_none() {
            return Err(AsterError::auth_forbidden(
                "the account for this email cannot be linked",
            ));
        }
        let flow_token = new_flow_token();
        if !external_auth_email_verification_flow_repo::replace_flow_token(
            state.writer_db(),
            flow.id,
            &flow.flow_token_hash,
            TokenHash::of(&flow_token).as_str(),
            now,
        )
        .await?
        {
            return Err(AsterError::contact_verification_invalid(
                "external auth email verification link has already been used",
            ));
        }
        return Ok(ExternalAuthEmailVerificationConfirmed {
            spent_binding_key,
            outcome: ExternalAuthEmailVerificationConfirmOutcome::SignInRequired(
                PendingExternalAuthEmailVerification {
                    flow_token,
                    browser_proof: browser_proof.clone(),
                    return_path: flow
                        .return_path
                        .unwrap_or_else(super::normalize::default_return_path),
                },
            ),
        });
    }

    if !RuntimeAuthPolicy::from_runtime_config(state.runtime_config()).allow_user_registration {
        return Err(auth_forbidden_with_code(
            ApiErrorCode::AuthRegistrationDisabled,
            "new user registration is disabled",
        ));
    }
    let claims = claims_with_verified_local_email(&flow, &email);
    // Where a confirm has checked the provider but not yet begun provisioning.
    aster_forge_db::pause_point!("external_auth.confirm.before_provisioning");
    let txn = aster_forge_db::transaction::begin(state.writer_db()).await?;
    let result = async {
        let consumed =
            external_auth_email_verification_flow_repo::mark_consumed_if_unused(&txn, flow.id, now)
                .await?;
        if !consumed {
            return Err(AsterError::contact_verification_invalid(
                "external auth email verification link has already been used",
            ));
        }
        // The provider may have been disabled or its domain policy changed since the check
        // above. Lock it after the flow (lock order: flow, provider) and provision under the
        // locked row, so an admin edit either commits first and is seen here or waits for this
        // transaction.
        let locked_provider = external_auth_provider_repo::lock_by_id(&txn, flow.provider_id)
            .await?
            .ok_or_else(|| AsterError::auth_forbidden("external auth provider is disabled"))?;
        let provisioned_at = state.clock().now(&locked_provider)?;
        let locked_provider = locked_provider.into_row();
        if !locked_provider.enabled {
            return Err(AsterError::auth_forbidden(
                "external auth provider is disabled",
            ));
        }
        provision_external_auth_user_with_verified_email(
            &txn,
            state,
            &locked_provider,
            &claims,
            provisioned_at,
        )
        .await
    }
    .await;

    let resolved = match result {
        Ok(resolved) => {
            aster_forge_db::transaction::commit(txn).await?;
            resolved
        }
        Err(error) => return Err(error),
    };
    Ok(ExternalAuthEmailVerificationConfirmed {
        spent_binding_key,
        outcome: ExternalAuthEmailVerificationConfirmOutcome::Login(
            ExternalAuthEmailVerificationConfirmResult {
                primary_login: ExternalAuthPrimaryLogin {
                    user: resolved.user,
                    return_path: flow
                        .return_path
                        .unwrap_or_else(super::normalize::default_return_path),
                    provider_key: provider.key,
                    issuer: claims.identity_namespace,
                    subject: claims.subject,
                    linked: resolved.linked,
                    auto_provisioned: resolved.auto_provisioned,
                },
            },
        ),
    })
}
