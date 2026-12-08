use std::net::IpAddr;

use aster_forge_auth::CredentialOutcome;

use crate::db::repository::{
    external_auth_email_verification_flow_repo, external_auth_provider_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::credentials::{self, CredentialCheck};
use crate::services::auth::local;

use super::normalize::normalize_flow_token;
use super::resolution::{
    claims_without_provider_email, link_external_auth_identity_to_authenticated_user,
};
use super::{
    ExternalAuthPasswordLinkRequest, ExternalAuthPasswordLinkResult, ExternalAuthPrimaryLogin,
};
use aster_forge_crypto::TokenHash;

/// Links the pending external identity carried by `input.flow_token` to an
/// existing local account, authenticated by identifier + password through the
/// credential verifier: the same login failure backoff as every other local
/// password path, and one hash with the runtime policy whether or not the
/// account exists. Consumes the flow and returns the resolved login.
pub async fn link_with_password(
    state: &impl SharedRuntimeState,
    input: ExternalAuthPasswordLinkRequest,
    source: IpAddr,
) -> Result<CredentialCheck<ExternalAuthPasswordLinkResult>> {
    let flow_token = normalize_flow_token(&input.flow_token)?;
    let identifier = input.identifier.trim();
    if identifier.is_empty() {
        return Err(AsterError::validation_error("identifier is required"));
    }
    if input.password.is_empty() {
        return Err(AsterError::validation_error("password is required"));
    }

    // The flow is consumed below by a compare-and-swap on its unused state.
    let now = crate::runtime::clock::consumption_time(
        state.clock(),
        "a concurrent consumption of this verification flow",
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
    let provider =
        external_auth_provider_repo::find_by_id(state.writer_db(), flow.provider_id).await?;
    if !provider.enabled {
        return Err(AsterError::auth_forbidden(
            "external auth provider is disabled",
        ));
    }

    let outcome = credentials::verify(state, identifier, &input.password, source, |parsed| {
        let parsed = parsed.clone();
        async move { credentials::find_local_account(state.writer_db(), &parsed).await }
    })
    .await?;
    let user = match outcome {
        CredentialOutcome::Accepted(verified) => verified.into_account().into_user(),
        CredentialOutcome::Rejected(rejection) => {
            tracing::debug!(
                reason = rejection.reason().as_str(),
                "external auth password link rejected credentials"
            );
            return Err(AsterError::auth_invalid_credentials("invalid credentials"));
        }
        CredentialOutcome::Backoff {
            retry_after_seconds,
        } => {
            return Ok(CredentialCheck::BackingOff {
                retry_after_seconds,
            });
        }
    };
    if !user.status.is_active() {
        return Err(AsterError::auth_forbidden("account is disabled"));
    }
    if !local::is_email_verified(&user) {
        return Err(AsterError::auth_pending_activation(
            "account pending activation",
        ));
    }

    let claims = claims_without_provider_email(&flow);
    let txn = aster_forge_db::transaction::begin(state.writer_db()).await?;
    let result = async {
        let consumed =
            external_auth_email_verification_flow_repo::mark_consumed_if_unused(&txn, flow.id, now)
                .await?;
        if !consumed {
            return Err(AsterError::contact_verification_invalid(
                "external auth login flow has already been used",
            ));
        }
        link_external_auth_identity_to_authenticated_user(&txn, &provider, &claims, user, now).await
    }
    .await;

    let resolved = match result {
        Ok(resolved) => {
            aster_forge_db::transaction::commit(txn).await?;
            resolved
        }
        Err(error) => return Err(error),
    };
    Ok(CredentialCheck::Completed(ExternalAuthPasswordLinkResult {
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
    }))
}
