use crate::db::repository::{
    external_auth_email_verification_flow_repo, external_auth_provider_repo,
};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local;

use super::normalize::normalize_flow_token;
use super::resolution::{
    claims_without_provider_email, link_external_auth_identity_to_authenticated_user,
};
use super::{
    ExternalAuthPasswordLinkRequest, ExternalAuthPasswordLinkResult, ExternalAuthPrimaryLogin,
};
use aster_forge_external_auth::normalize::token_hash;

const DUMMY_PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRmb3JkdW1teQ$uLpdZ2ciOQUUMGrye7Tyvz/vZ/saqtJiqQBvovmG6ms";

/// Links the pending external identity carried by `input.flow_token` to an
/// existing local account, authenticated by identifier + password. Uses a
/// dummy Argon2 hash for unknown identifiers so response timing does not
/// reveal account existence. Consumes the flow and returns the resolved login.
pub async fn link_with_password(
    state: &impl SharedRuntimeState,
    input: ExternalAuthPasswordLinkRequest,
    _ip_address: Option<&str>,
    _user_agent: Option<&str>,
) -> Result<ExternalAuthPasswordLinkResult> {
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
        token_hash(&flow_token).as_str(),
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

    let user = local::shared::find_user_by_identifier(state.writer_db(), identifier).await?;
    let password_hash = user
        .as_ref()
        .map(|user| user.password_hash.as_str())
        .unwrap_or(DUMMY_PASSWORD_HASH);
    if !crate::services::auth::local::verify_user_password(state, &input.password, password_hash)
        .await?
    {
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    }
    let Some(user) = user else {
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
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
    Ok(ExternalAuthPasswordLinkResult {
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
