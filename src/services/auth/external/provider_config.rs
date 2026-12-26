//! A provider row as the external sign-in reads it: the driver's configuration, with its client
//! secret opened, and the policy Forge's external flows judge a sign-in with.

use aster_forge_auth::external::sign_in::{AccountCreation, ProviderPolicy};
use aster_forge_external_auth::provider::{
    ExternalAuthProviderConfig, ExternalAuthProviderOptions, MicrosoftTenantId, microsoft,
    parse_external_auth_provider_options,
};
use aster_yggdrasil_migration::secrets::{SealedSecretSubject, SecretKeys};
use aster_yggdrasil_model::entities::external_auth_provider;
use aster_yggdrasil_model::types::external_auth::ExternalAuthAccountCreation;

use crate::api::error_code::AsterErrorCode;
use crate::config::{Config, RuntimeConfig};
use crate::errors::{AsterError, Result};
use crate::utils::OUTBOUND_HTTP_USER_AGENT;

use super::normalize::parse_allowed_domains;

/// The driver configuration of `provider`, its client secret opened with the master key.
///
/// # Errors
///
/// A configuration error naming the provider when its stored secret does not open (the master
/// key is not the one it was sealed with): restore that key, or set the secret again. The
/// `stored_options` error when its stored options are unreadable.
pub fn driver_config(
    config: &Config,
    provider: &external_auth_provider::Model,
) -> Result<ExternalAuthProviderConfig> {
    let client_secret = provider
        .sealed_client_secret
        .as_deref()
        .map(|envelope| open_client_secret(&config.secrets.keys(), provider.id, envelope))
        .transpose()?;
    config_with_secret(provider, client_secret)
}

/// The driver configuration of `provider` with `client_secret`: the sealed one opened, a draft's,
/// or none where only the provider's endpoints matter.
///
/// # Errors
///
/// The [`stored_options`] error when the provider's stored options are unreadable.
pub(super) fn config_with_secret(
    provider: &external_auth_provider::Model,
    client_secret: Option<String>,
) -> Result<ExternalAuthProviderConfig> {
    Ok(ExternalAuthProviderConfig {
        id: provider.id,
        key: provider.key.clone(),
        provider_kind: provider.provider_kind.into(),
        protocol: provider.protocol.into(),
        options: stored_options(provider)?,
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
    })
}

/// The stored options of `provider`; an empty value means no options.
///
/// # Errors
///
/// `external_auth.provider_misconfigured` when the stored value is not an options document: the
/// provider refuses every sign-in, and its settings show the options as unreadable, until an
/// administrator saves them again. Neither the value nor the decoder's message is logged or
/// answered (the value is the administrator's).
pub(super) fn stored_options(
    provider: &external_auth_provider::Model,
) -> Result<ExternalAuthProviderOptions> {
    parse_external_auth_provider_options(provider.options.as_ref()).map_err(|error| {
        tracing::warn!(
            provider_id = provider.id,
            %error,
            "an external sign-in provider's stored options are unreadable"
        );
        AsterError::internal_error_code(
            AsterErrorCode::ExternalAuthProviderMisconfigured,
            "this sign-in provider's stored options are unreadable; an administrator must save them again",
        )
    })
}

fn open_client_secret(keys: &SecretKeys, provider_id: i64, envelope: &str) -> Result<String> {
    keys.open(
        &SealedSecretSubject::ProviderClientSecret { provider_id },
        envelope,
    )
    .map_err(|error| {
        tracing::warn!(provider_id, %error, "a provider client secret did not open");
        AsterError::config_error(error.to_string())
    })
}

/// Whether mail delivery is configured (an SMTP host and a from address), as the external
/// sign-in's policy reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailDelivery {
    /// Mail delivery is configured: a confirmation link can be sent.
    Configured,
    /// Mail delivery is not configured: no confirmation link can be sent.
    Unconfigured,
}

impl MailDelivery {
    /// The mail delivery the runtime configuration gives now (an SMTP host and a from address).
    #[must_use]
    pub fn of(runtime_config: &RuntimeConfig) -> Self {
        if runtime_config.mail_settings().is_configured() {
            Self::Configured
        } else {
            Self::Unconfigured
        }
    }

    /// Refuses a step that needs the mail step's confirmation link while mail delivery is not
    /// configured.
    ///
    /// # Errors
    ///
    /// `mail.not_configured` while mail delivery is not configured.
    pub fn require_configured(self) -> Result<()> {
        match self {
            Self::Configured => Ok(()),
            Self::Unconfigured => Err(AsterError::mail_not_configured(
                "configure mail delivery before confirming an email address by mail",
            )),
        }
    }
}

/// The external sign-in policy of `provider` under Yggdrasil's settings: the policy Forge's
/// external flows read, and the mail delivery the callback and the mail step consult.
#[derive(Clone, Debug)]
pub struct ExternalSignInPolicy {
    /// The policy Forge's external flows read.
    pub provider: ProviderPolicy,
    mail_delivery: MailDelivery,
}

impl ExternalSignInPolicy {
    /// Refuses a sign-in step that needs the mail step's confirmation link while mail delivery
    /// is not configured.
    ///
    /// # Errors
    ///
    /// `mail.not_configured` while mail delivery is not configured.
    pub fn require_mail_delivery(&self) -> Result<()> {
        self.mail_delivery.require_configured()
    }
}

/// The policy Forge's external flows judge a sign-in through `provider` with; `registration_open`
/// says whether the instance takes new accounts at all, and `mail_delivery` whether mail delivery
/// can send a confirmation link.
///
/// A stored trusted tenant that no longer fits the provider (its tenant changed outside the admin
/// form, which refuses that) counts as none, with a warning, so sign-ins go on without the
/// authority instead of failing.
///
/// Without mail delivery a provider stored to create accounts after mail confirmation creates
/// them at the first sign-in instead: the confirmation the setting asks for could never be sent.
/// An address the provider does not vouch for is then refused (`mail.not_configured`) by the
/// sign-in itself, never sent to the mail step: the returned policy's
/// [`require_mail_delivery`](ExternalSignInPolicy::require_mail_delivery) says so for the
/// callback and the mail step.
///
/// # Errors
///
/// A configuration error when a stored domain list does not parse.
pub fn provider_policy(
    provider: &external_auth_provider::Model,
    registration_open: bool,
    mail_delivery: MailDelivery,
) -> Result<ExternalSignInPolicy> {
    let allowed_domains = parse_allowed_domains(provider.allowed_domains.as_deref())?;
    Ok(ExternalSignInPolicy {
        provider: ProviderPolicy {
            enabled: provider.enabled,
            display_name: provider.display_name.clone(),
            kind: provider.provider_kind.into(),
            account_creation: match provider.account_creation {
                ExternalAuthAccountCreation::Immediate => AccountCreation::Immediate,
                ExternalAuthAccountCreation::AfterMailConfirmation
                    if mail_delivery == MailDelivery::Unconfigured =>
                {
                    AccountCreation::Immediate
                }
                ExternalAuthAccountCreation::AfterMailConfirmation => {
                    AccountCreation::AfterMailConfirmation
                }
            },
            registration_open,
            allowed_domains: (!allowed_domains.is_empty()).then_some(allowed_domains),
            authoritative_domains: parse_allowed_domains(
                provider.authoritative_domains.as_deref(),
            )?,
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
        },
        mail_delivery,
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
    microsoft::trusted_tenant(&config_with_secret(provider, None)?, tenant)
        .map_err(AsterError::from)
}

#[cfg(test)]
mod tests;
