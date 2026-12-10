//! A provider row as the external sign-in reads it: the driver's configuration, with its client
//! secret opened, and the policy Forge's external flows judge a sign-in with.

use aster_forge_auth::external::sign_in::{AccountCreation, ProviderPolicy};
use aster_forge_external_auth::provider::{
    ExternalAuthProviderConfig, MicrosoftTenantId, microsoft,
};
use aster_yggdrasil_migration::provider_secrets::ClientSecretKeys;
use aster_yggdrasil_model::entities::external_auth_provider;
use aster_yggdrasil_model::types::external_auth::{
    ExternalAuthAccountCreation, parse_external_auth_provider_options,
};

use crate::config::Config;
use crate::errors::{AsterError, Result};
use crate::utils::OUTBOUND_HTTP_USER_AGENT;

use super::normalize::parse_allowed_domains;

/// The key the providers' client secrets are sealed with: the product master key
/// (`secrets.master_key`) through the client secrets' own context.
pub(super) fn client_secret_keys(config: &Config) -> ClientSecretKeys {
    ClientSecretKeys::new(config.secrets.master_key.clone())
}

/// The driver configuration of `provider`, its client secret opened with the master key.
///
/// # Errors
///
/// A configuration error naming the provider when its stored secret does not open (the master
/// key is not the one it was sealed with): restore that key, or set the secret again.
pub fn driver_config(
    config: &Config,
    provider: &external_auth_provider::Model,
) -> Result<ExternalAuthProviderConfig> {
    let client_secret = provider
        .sealed_client_secret
        .as_deref()
        .map(|envelope| open_client_secret(&client_secret_keys(config), provider.id, envelope))
        .transpose()?;
    Ok(config_with_secret(provider, client_secret))
}

/// The driver configuration of `provider` with `client_secret`: the sealed one opened, a draft's,
/// or none where only the provider's endpoints matter.
pub(super) fn config_with_secret(
    provider: &external_auth_provider::Model,
    client_secret: Option<String>,
) -> ExternalAuthProviderConfig {
    ExternalAuthProviderConfig {
        id: provider.id,
        key: provider.key.clone(),
        provider_kind: provider.provider_kind.into(),
        protocol: provider.protocol.into(),
        options: parse_external_auth_provider_options(provider.options.as_ref()).into(),
        issuer_url: provider.issuer_url.clone(),
        authorization_url: provider.authorization_url.clone(),
        token_url: provider.token_url.clone(),
        userinfo_url: provider.userinfo_url.clone(),
        client_id: provider.client_id.clone(),
        client_secret,
        scopes: provider.scopes.clone(),
        subject_claim: provider.subject_claim.clone(),
        username_claim: provider.username_claim.clone(),
        display_name_claim: provider.display_name_claim.clone(),
        email_claim: provider.email_claim.clone(),
        email_verified_claim: provider.email_verified_claim.clone(),
        groups_claim: provider.groups_claim.clone(),
        avatar_url_claim: provider.avatar_url_claim.clone(),
        outbound_http_user_agent: Some(OUTBOUND_HTTP_USER_AGENT.to_owned()),
        outbound_http_client: None,
    }
}

fn open_client_secret(keys: &ClientSecretKeys, provider_id: i64, envelope: &str) -> Result<String> {
    let refused = || {
        AsterError::config_error(format!(
            "the client secret of external sign-in provider #{provider_id} does not open with \
             secrets.master_key; restore the key it was stored with, or set the secret again"
        ))
    };
    let opened = keys.open(provider_id, envelope).map_err(|error| {
        tracing::warn!(provider_id, %error, "a provider client secret did not open");
        refused()
    })?;
    String::from_utf8(opened.into_plaintext().to_vec()).map_err(|_| refused())
}

/// The policy Forge's external flows judge a sign-in through `provider` with; `registration_open`
/// says whether the instance takes new accounts at all.
///
/// A stored trusted tenant that no longer fits the provider (its tenant changed outside the admin
/// form, which refuses that) counts as none, with a warning, so sign-ins go on without the
/// authority instead of failing.
///
/// # Errors
///
/// A configuration error when a stored domain list does not parse.
pub fn provider_policy(
    provider: &external_auth_provider::Model,
    registration_open: bool,
) -> Result<ProviderPolicy> {
    let allowed_domains = parse_allowed_domains(provider.allowed_domains.as_deref())?;
    Ok(ProviderPolicy {
        enabled: provider.enabled,
        display_name: provider.display_name.clone(),
        kind: provider.provider_kind.into(),
        account_creation: match provider.account_creation {
            ExternalAuthAccountCreation::Immediate => AccountCreation::Immediate,
            ExternalAuthAccountCreation::AfterMailConfirmation => {
                AccountCreation::AfterMailConfirmation
            }
        },
        registration_open,
        allowed_domains: (!allowed_domains.is_empty()).then_some(allowed_domains),
        authoritative_domains: parse_allowed_domains(provider.authoritative_domains.as_deref())?,
        trusted_tenant: provider.trusted_tenant.as_deref().and_then(|tenant| {
            trusted_tenant(provider, tenant)
                .inspect_err(|error| {
                    tracing::warn!(
                        provider_id = provider.id,
                        %error,
                        "the trusted tenant no longer fits the provider; treated as none"
                    );
                })
                .ok()
        }),
    })
}

/// `tenant` as the trusted tenant of `provider`: a tenant ID of a Microsoft provider configured
/// with that single tenant. The admin form saves only what this accepts.
///
/// # Errors
///
/// The validation error naming `trusted_tenant` and the problem.
pub(super) fn trusted_tenant(
    provider: &external_auth_provider::Model,
    tenant: &str,
) -> Result<MicrosoftTenantId> {
    microsoft::trusted_tenant(&config_with_secret(provider, None), tenant).map_err(AsterError::from)
}
