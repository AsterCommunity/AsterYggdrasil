use chrono::Duration;
use sea_orm::ActiveValue::Set;

use crate::api::api_error_code::ApiErrorCode;
use crate::config::{auth_runtime::RuntimeAuthPolicy, branding};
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

use super::normalize::{
    email_domain_allowed, normalize_email_for_external_auth, normalize_flow_token,
};
use super::resolution::{
    ExternalAuthUserClaims, claims_with_verified_local_email,
    resolve_external_auth_user_with_verified_email,
};
use super::{
    EMAIL_VERIFICATION_FLOW_TTL_SECS, ExternalAuthEmailVerificationConfirmResult,
    ExternalAuthEmailVerificationStartRequest, ExternalAuthEmailVerificationStartResponse,
    ExternalAuthPrimaryLogin, PendingExternalAuthEmailVerification,
};
use aster_forge_external_auth::normalize::token_hash;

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
    let flow_token = format!("oev_{}", aster_forge_utils::id::new_short_token());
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
            flow_token_hash: Set(token_hash(&flow_token).into()),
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
        return_path: return_path.unwrap_or_else(super::normalize::default_return_path),
    })
}

/// Attaches an email address to a pending external auth verification flow,
/// validates provider/domain/registration policy, and enqueues the
/// verification email. The flow can only request one email; repeat calls fail.
pub async fn start_email_verification(
    state: &impl SharedRuntimeState,
    input: ExternalAuthEmailVerificationStartRequest,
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
        token_hash(&flow_token).as_str(),
        now,
    )
    .await?
    .ok_or_else(|| {
        AsterError::contact_verification_invalid("external auth email verification flow is invalid")
    })?;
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

    match user_repo::find_by_email(state.writer_db(), &email).await? {
        Some(user) => {
            if !user.status.is_active() {
                return Err(AsterError::auth_forbidden("account is disabled"));
            }
            if user.email_verified_at.is_none() {
                return Err(AsterError::auth_forbidden(
                    "local account email is not verified",
                ));
            }
        }
        None => {
            let auth_policy = RuntimeAuthPolicy::from_runtime_config(state.runtime_config());
            if !auth_policy.allow_user_registration {
                return Err(auth_forbidden_with_code(
                    ApiErrorCode::AuthRegistrationDisabled,
                    "new user registration is disabled",
                ));
            }
        }
    }

    let verification_token = sender::build_verification_token();
    let verification_token_hash = token_hash(&verification_token);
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
            Ok(ExternalAuthEmailVerificationStartResponse {
                message: "external auth email verification email sent".to_string(),
            })
        }
        Err(error) => Err(error),
    }
}

/// Consumes the emailed verification token, marks the flow used exactly once,
/// and resolves the login as if the provider email were verified (link,
/// auto-link by verified email, or auto-provision).
pub async fn confirm_email_verification(
    state: &impl SharedRuntimeState,
    token: &str,
    _ip_address: Option<&str>,
    _user_agent: Option<&str>,
) -> Result<ExternalAuthEmailVerificationConfirmResult> {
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
        token_hash(token).as_str(),
        now,
    )
    .await?
    .ok_or_else(|| {
        AsterError::contact_verification_invalid("external auth email verification link is invalid")
    })?;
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

    let claims = claims_with_verified_local_email(&flow, &email);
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
        resolve_external_auth_user_with_verified_email(&txn, state, &provider, &claims, now).await
    }
    .await;

    let resolved = match result {
        Ok(resolved) => {
            aster_forge_db::transaction::commit(txn).await?;
            resolved
        }
        Err(error) => return Err(error),
    };
    Ok(ExternalAuthEmailVerificationConfirmResult {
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
    })
}
