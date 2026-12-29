use aster_forge_auth::AuthConnection;
use aster_forge_auth::external::store::ProviderId;
use aster_forge_auth::sessions::{Recency, SessionLock, SessionProof};
use aster_forge_db::clock::WaitBound;
use aster_forge_db::transaction::with_transaction;
use sea_orm::{
    ActiveModelTrait as _, ActiveValue::Set, ConnectionTrait, DatabaseConnection, IntoActiveModel,
    TryIntoModel as _,
};

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::external_auth_provider_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::utils::OUTBOUND_HTTP_USER_AGENT;
use aster_forge_api::{CursorPage, PageLimit, StringIdCursor};
use aster_forge_external_auth::provider::microsoft::{
    normalize_microsoft_tenant_input, normalize_microsoft_tenant_or_issuer_url,
};
use aster_forge_external_auth::provider::normalize::{
    self as forge_normalize, EndpointRequirement,
};
use aster_forge_external_auth::provider::{
    ExternalAuthProviderConfig, ExternalAuthProviderDescriptor, ProviderEndpoint, default_registry,
    parse_external_auth_provider_options,
};
use aster_forge_utils::url::RequestOrigin;
use aster_yggdrasil_model::entities::external_auth_provider;
use aster_yggdrasil_model::types::{
    external_auth::ExternalAuthAccountCreation, external_auth::ExternalAuthProviderKind,
    external_auth::ExternalAuthProviderOptions,
    external_auth::MicrosoftExternalAuthProviderOptions,
    external_auth::serialize_external_auth_provider_options,
};

use super::normalize::{SecretChange, callback_url, secret_change};
use super::normalize::{
    normalize_allowed_domains, normalize_icon_url_input, normalize_optional_claim,
    normalize_required, normalize_scopes, normalize_scopes_with_default, normalize_secret_create,
    parse_allowed_domains,
};
use super::provider_config::{driver_config, stored_options, trusted_tenant};
use super::{
    AdminExternalAuthProviderInfo, CreateExternalAuthProviderInput, ExternalAuthProviderKindInfo,
    ExternalAuthProviderTestCheck, ExternalAuthProviderTestParamsInput,
    ExternalAuthProviderTestResult, ExternalAuthPublicProvider, UpdateExternalAuthProviderInput,
};
use super::{EXTERNAL_AUTH_IDENTITY_NAMESPACE_MAX_LEN, EXTERNAL_AUTH_URL_MAX_LEN, REDACTED_SECRET};

fn descriptor_to_info(descriptor: ExternalAuthProviderDescriptor) -> ExternalAuthProviderKindInfo {
    ExternalAuthProviderKindInfo {
        kind: descriptor.kind.into(),
        protocol: descriptor.protocol.into(),
        display_name: descriptor.display_name.to_string(),
        description: descriptor.description.to_string(),
        default_scopes: descriptor.default_scopes.to_string(),
        issuer_url_required: descriptor.issuer_url_required,
        manual_endpoint_configuration_supported: descriptor.manual_endpoint_configuration_supported,
        authorization_url_required: descriptor.authorization_url_required,
        token_url_required: descriptor.token_url_required,
        userinfo_url_required: descriptor.userinfo_url_required,
        supports_discovery: descriptor.supports_discovery,
        supports_pkce: descriptor.supports_pkce,
        supports_email_verified_claim: descriptor.supports_email_verified_claim,
    }
}

pub(super) fn provider_to_public(
    model: external_auth_provider::Model,
) -> ExternalAuthPublicProvider {
    ExternalAuthPublicProvider {
        key: model.key,
        kind: model.provider_kind,
        display_name: model.display_name,
        icon_url: model.icon_url,
    }
}

fn provider_to_admin(
    model: external_auth_provider::Model,
    callback_url: Option<String>,
) -> Result<AdminExternalAuthProviderInfo> {
    let allowed_domains = parse_allowed_domains(model.allowed_domains.as_deref())?;
    // An unreadable row is listed, marked, with empty options: saving its options repairs it.
    let (options, options_unreadable) = match stored_options(&model) {
        Ok(stored) => (
            normalize_provider_options(model.provider_kind, stored.into())?,
            false,
        ),
        Err(_) => (ExternalAuthProviderOptions::default(), true),
    };
    let issuer_url = match model.provider_kind {
        ExternalAuthProviderKind::Oidc | ExternalAuthProviderKind::GenericOAuth2 => {
            model.issuer_url
        }
        // Other kinds keep no stored issuer URL: their driver derives the endpoint, and a
        // Microsoft tenant lives in the options.
        ExternalAuthProviderKind::GitHub
        | ExternalAuthProviderKind::Google
        | ExternalAuthProviderKind::Microsoft
        | ExternalAuthProviderKind::Qq => None,
    };
    let authorization_url = admin_manual_endpoint(model.provider_kind, model.authorization_url);
    let token_url = admin_manual_endpoint(model.provider_kind, model.token_url);
    let userinfo_url = admin_manual_endpoint(model.provider_kind, model.userinfo_url);
    Ok(AdminExternalAuthProviderInfo {
        id: model.id,
        key: model.key,
        callback_url,
        provider_kind: model.provider_kind,
        protocol: model.protocol,
        display_name: model.display_name,
        icon_url: model.icon_url,
        options,
        options_unreadable,
        issuer_url,
        authorization_url,
        token_url,
        userinfo_url,
        client_id: model.client_id,
        client_secret: model
            .sealed_client_secret
            .as_ref()
            .map(|_| REDACTED_SECRET.to_string()),
        client_secret_configured: model.sealed_client_secret.is_some(),
        scopes: model.scopes,
        enabled: model.enabled,
        account_creation: model.account_creation,
        subject_claim: model.subject_claim,
        username_claim: model.username_claim,
        display_name_claim: model.display_name_claim,
        email_claim: model.email_claim,
        email_verified_claim: model.email_verified_claim,
        groups_claim: model.groups_claim,
        avatar_url_claim: model.avatar_url_claim,
        allowed_domains,
        authoritative_domains: parse_allowed_domains(model.authoritative_domains.as_deref())?,
        trusted_tenant: model.trusted_tenant,
        created_at: model.created_at,
        updated_at: model.updated_at,
    })
}

fn admin_manual_endpoint(
    provider_kind: ExternalAuthProviderKind,
    value: Option<String>,
) -> Option<String> {
    match provider_kind {
        ExternalAuthProviderKind::Oidc | ExternalAuthProviderKind::GenericOAuth2 => value,
        ExternalAuthProviderKind::GitHub
        | ExternalAuthProviderKind::Google
        | ExternalAuthProviderKind::Microsoft
        | ExternalAuthProviderKind::Qq => None,
    }
}

fn external_auth_provider_config_from_test_params(
    input: ExternalAuthProviderTestParamsInput,
) -> Result<ExternalAuthProviderConfig> {
    let descriptor = default_registry()
        .descriptor_for(input.provider_kind.into())
        .map_err(AsterError::from)?;
    let options = normalize_provider_options_from_test_params(
        input.provider_kind,
        input.options,
        input.issuer_url.as_deref(),
    )?;
    Ok(ExternalAuthProviderConfig {
        id: 0,
        key: "draft".to_string(),
        provider_kind: input.provider_kind.into(),
        protocol: descriptor.protocol,
        options: options.into(),
        issuer_url: normalize_provider_issuer_url_input(
            input.provider_kind,
            input.issuer_url,
            descriptor.requirement(ProviderEndpoint::Issuer),
            true,
        )?,
        authorization_url: forge_normalize::normalize_manual_endpoint_input(
            input.authorization_url,
            "authorization_url",
            descriptor.requirement(ProviderEndpoint::Authorization),
            EXTERNAL_AUTH_URL_MAX_LEN,
        )?,
        token_url: forge_normalize::normalize_manual_endpoint_input(
            input.token_url,
            "token_url",
            descriptor.requirement(ProviderEndpoint::Token),
            EXTERNAL_AUTH_URL_MAX_LEN,
        )?,
        userinfo_url: forge_normalize::normalize_manual_endpoint_input(
            input.userinfo_url,
            "userinfo_url",
            descriptor.requirement(ProviderEndpoint::Userinfo),
            EXTERNAL_AUTH_URL_MAX_LEN,
        )?,
        client_id: normalize_required(&input.client_id, "client_id", 512)?,
        client_secret: normalize_secret_create(input.client_secret),
        scopes: normalize_scopes_with_default(
            input.scopes.as_deref(),
            descriptor.default_scopes,
            descriptor.protocol.into(),
        )?,
        subject_claim: None,
        username_claim: None,
        display_name_claim: None,
        email_claim: None,
        email_verified_claim: None,
        groups_claim: None,
        avatar_url_claim: None,
        outbound_http_user_agent: Some(OUTBOUND_HTTP_USER_AGENT.to_string()),
        outbound_http_client: None,
    })
}

fn map_driver_test_result(
    result: aster_forge_external_auth::provider::ExternalAuthProviderTestResult,
) -> ExternalAuthProviderTestResult {
    ExternalAuthProviderTestResult {
        provider: result.provider,
        issuer: result.issuer,
        authorization_endpoint: result.authorization_endpoint,
        token_endpoint: result.token_endpoint,
        userinfo_endpoint: result.userinfo_endpoint,
        jwks_key_count: result.jwks_key_count,
        checks: result
            .checks
            .into_iter()
            .map(|check| ExternalAuthProviderTestCheck {
                name: check.name,
                success: check.success,
                message: check.message,
            })
            .collect(),
    }
}

fn normalize_provider_issuer_url_input(
    provider_kind: ExternalAuthProviderKind,
    value: Option<String>,
    requirement: EndpointRequirement,
    allow_test_override: bool,
) -> Result<Option<String>> {
    match provider_kind {
        ExternalAuthProviderKind::Oidc | ExternalAuthProviderKind::GenericOAuth2 => {
            forge_normalize::normalize_issuer_url_input(
                value,
                requirement,
                EXTERNAL_AUTH_IDENTITY_NAMESPACE_MAX_LEN,
            )
            .map_err(AsterError::from)
        }
        ExternalAuthProviderKind::Microsoft if allow_test_override => {
            Ok(normalize_microsoft_tenant_or_issuer_url(value)?)
        }
        ExternalAuthProviderKind::Microsoft => normalize_specialized_issuer_url_input(
            provider_kind,
            value,
            "Use options.microsoft.tenant for Microsoft providers",
        ),
        ExternalAuthProviderKind::Google if allow_test_override => {
            forge_normalize::normalize_issuer_url_input(
                value,
                EndpointRequirement::Optional,
                EXTERNAL_AUTH_IDENTITY_NAMESPACE_MAX_LEN,
            )
            .map_err(AsterError::from)
        }
        ExternalAuthProviderKind::GitHub
        | ExternalAuthProviderKind::Google
        | ExternalAuthProviderKind::Qq => normalize_specialized_issuer_url_input(
            provider_kind,
            value,
            "Dedicated external auth providers use fixed endpoints",
        ),
    }
}

fn normalize_specialized_issuer_url_input(
    provider_kind: ExternalAuthProviderKind,
    value: Option<String>,
    message: &str,
) -> Result<Option<String>> {
    if value.as_deref().is_none_or(|value| value.trim().is_empty()) {
        return Ok(None);
    }
    Err(AsterError::validation_error_code(
        AsterErrorCode::ExternalAuthIssuerUrlNotConfigurable,
        format!(
            "issuer_url is not configurable for {} providers. {message}.",
            provider_kind.as_str()
        ),
    ))
}

fn normalize_provider_options(
    provider_kind: ExternalAuthProviderKind,
    mut options: ExternalAuthProviderOptions,
) -> Result<ExternalAuthProviderOptions> {
    options = options.normalized();
    match provider_kind {
        ExternalAuthProviderKind::Microsoft => {
            let tenant = normalize_microsoft_tenant_input(
                options
                    .microsoft
                    .as_ref()
                    .map(|options| options.tenant.clone()),
            )?;
            options.microsoft = Some(MicrosoftExternalAuthProviderOptions::new(tenant));
        }
        ExternalAuthProviderKind::Oidc
        | ExternalAuthProviderKind::GenericOAuth2
        | ExternalAuthProviderKind::GitHub
        | ExternalAuthProviderKind::Google
        | ExternalAuthProviderKind::Qq
            if options.microsoft.is_some() =>
        {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::ExternalAuthProviderOptionsInvalid,
                format!(
                    "microsoft provider options are not valid for {} providers",
                    provider_kind.as_str()
                ),
            ));
        }
        ExternalAuthProviderKind::Oidc
        | ExternalAuthProviderKind::GenericOAuth2
        | ExternalAuthProviderKind::GitHub
        | ExternalAuthProviderKind::Google
        | ExternalAuthProviderKind::Qq => {}
    }
    Ok(options)
}

fn normalize_provider_options_from_create(
    provider_kind: ExternalAuthProviderKind,
    options: Option<ExternalAuthProviderOptions>,
) -> Result<ExternalAuthProviderOptions> {
    let mut options = options.unwrap_or_default().normalized();
    if provider_kind == ExternalAuthProviderKind::Microsoft && options.microsoft.is_none() {
        let tenant = normalize_microsoft_tenant_input(None)?;
        options.microsoft = Some(MicrosoftExternalAuthProviderOptions::new(tenant));
    }
    normalize_provider_options(provider_kind, options)
}

fn normalize_provider_options_from_test_params(
    provider_kind: ExternalAuthProviderKind,
    options: Option<ExternalAuthProviderOptions>,
    issuer_url: Option<&str>,
) -> Result<ExternalAuthProviderOptions> {
    if provider_kind == ExternalAuthProviderKind::Microsoft && issuer_url.is_some() {
        return Ok(options.unwrap_or_default().normalized());
    }
    normalize_provider_options(provider_kind, options.unwrap_or_default())
}

fn serialize_options(
    options: &ExternalAuthProviderOptions,
) -> Result<aster_yggdrasil_model::types::external_auth::StoredExternalAuthProviderOptions> {
    serialize_external_auth_provider_options(options).map_err(|error| {
        AsterError::internal_error(format!("serialize external auth provider options: {error}"))
    })
}

/// Backfills the Microsoft tenant of provider rows written before the per-kind options
/// existed: the tenant embedded in the stored `issuer_url` moves into `options.microsoft`
/// and the URL column is cleared — the exact shape the admin form saves today. Rows that
/// already carry options need nothing; a row whose stored options or issuer URL do not
/// parse is left untouched with a warning (an administrator repairs it by saving the
/// provider), and the next boot scans it again. Sign-ins never depended on this: Forge's
/// driver derives the tenant from the stored `issuer_url` itself.
// TODO(1.0): remove the backfill; remove when v0.1.0-beta.4 ships (an instance's first boot
// on this release rewrites its remaining pre-options rows, and every boot after that finds
// none).
pub async fn ensure_microsoft_tenant_options(db: &DatabaseConnection) -> Result<usize> {
    let migrated =
        aster_forge_db::transaction::with_transaction(db, async |txn| -> Result<usize> {
        let rows = external_auth_provider_repo::find_all_by_kind(
            txn,
            ExternalAuthProviderKind::Microsoft,
        )
        .await?;
        let mut migrated: usize = 0;
        for provider in rows {
            let options: ExternalAuthProviderOptions =
                match parse_external_auth_provider_options(provider.options.as_ref()) {
                    Ok(options) => options.into(),
                Err(error) => {
                    tracing::warn!(
                        provider_id = provider.id,
                        %error,
                        "a Microsoft provider's stored options are unreadable; the tenant backfill leaves the row untouched"
                    );
                    continue;
                }
            };
            if options.microsoft.is_some() {
                continue;
            }
            let Some(issuer_url) = provider
                .issuer_url
                .as_deref()
                .map(str::trim)
                .filter(|url| !url.is_empty())
            else {
                tracing::warn!(
                    provider_id = provider.id,
                    "a Microsoft provider predates the tenant options but stores no issuer URL; the tenant backfill leaves the row untouched"
                );
                continue;
            };
            let tenant = match normalize_microsoft_tenant_input(Some(issuer_url.to_owned())) {
                Ok(tenant) => tenant,
                Err(error) => {
                    tracing::warn!(
                        provider_id = provider.id,
                        %error,
                        "the stored issuer URL of a Microsoft provider does not name a tenant; the tenant backfill leaves the row untouched"
                    );
                    continue;
                }
            };
            let mut options = options;
            options.microsoft = Some(MicrosoftExternalAuthProviderOptions::new(tenant));
            let serialized = match serialize_options(&options) {
                Ok(serialized) => serialized,
                Err(error) => {
                    tracing::warn!(
                        provider_id = provider.id,
                        %error,
                        "the backfilled options of a Microsoft provider do not serialize; the tenant backfill leaves the row untouched"
                    );
                    continue;
                }
            };
            let mut active = provider.into_active_model();
            active.options = Set(serialized);
            active.issuer_url = Set(None);
            external_auth_provider_repo::update(txn, active).await?;
            migrated = migrated.saturating_add(1);
        }
        Ok(migrated)
    })
    .await?;
    if migrated > 0 {
        tracing::info!(
            migrated,
            "backfilled Microsoft provider tenant options from stored issuer URLs"
        );
    }
    Ok(migrated)
}

#[cfg(test)]
mod tests;

/// Lists all enabled providers for the public login page. Providers whose
/// kind has no registered driver are hidden.
pub async fn list_public_providers(
    state: &impl SharedRuntimeState,
) -> Result<Vec<ExternalAuthPublicProvider>> {
    Ok(external_auth_provider_repo::find_enabled(state.writer_db())
        .await?
        .into_iter()
        .filter(|provider| default_registry().contains(provider.provider_kind.into()))
        .map(provider_to_public)
        .collect())
}

/// Cursor-paginated variant of [`list_public_providers`], ordered by
/// `(display_name, id)`; `limit` is the handler's page size.
pub async fn list_public_providers_paginated(
    state: &impl SharedRuntimeState,
    limit: PageLimit,
    after: Option<(String, i64)>,
) -> Result<CursorPage<ExternalAuthPublicProvider, StringIdCursor>> {
    let page = external_auth_provider_repo::find_enabled_cursor(
        state.writer_db(),
        limit,
        after,
        default_registry().supported_kinds().map(Into::into),
    )
    .await?;
    let items = page.items.into_iter().map(provider_to_public).collect();
    Ok(CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Lists enabled public providers restricted to one kind (e.g. only OIDC).
pub async fn list_public_providers_by_kind(
    state: &impl SharedRuntimeState,
    provider_kind: ExternalAuthProviderKind,
) -> Result<Vec<ExternalAuthPublicProvider>> {
    Ok(
        external_auth_provider_repo::find_enabled_by_kind(state.writer_db(), provider_kind)
            .await?
            .into_iter()
            .filter(|provider| default_registry().contains(provider.provider_kind.into()))
            .map(provider_to_public)
            .collect(),
    )
}

/// Cursor-paginated variant of [`list_public_providers_by_kind`], ordered by
/// `(display_name, id)`; `limit` is the handler's page size. Kinds without a registered
/// driver are excluded from the query itself, so `total` never counts rows the page hides.
pub async fn list_public_providers_by_kind_paginated(
    state: &impl SharedRuntimeState,
    provider_kind: ExternalAuthProviderKind,
    limit: PageLimit,
    after: Option<(String, i64)>,
) -> Result<CursorPage<ExternalAuthPublicProvider, StringIdCursor>> {
    let page = external_auth_provider_repo::find_enabled_by_kind_cursor(
        state.writer_db(),
        provider_kind,
        limit,
        after,
        default_registry().supported_kinds().map(Into::into),
    )
    .await?;
    let items = page.items.into_iter().map(provider_to_public).collect();
    Ok(CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Cursor-paginated admin listing of every configured provider, including
/// disabled ones, ordered by `(display_name, id)`; `limit` is the handler's page size. Kinds without a registered driver are excluded.
pub async fn list_admin_providers(
    state: &impl SharedRuntimeState,
    origin: &RequestOrigin,
    limit: PageLimit,
    after: Option<(String, i64)>,
) -> Result<CursorPage<AdminExternalAuthProviderInfo, StringIdCursor>> {
    let page = external_auth_provider_repo::find_cursor(
        state.writer_db(),
        limit,
        after,
        default_registry().supported_kinds().map(Into::into),
    )
    .await?;
    let callback = callback_url(state, origin);
    let items = page
        .items
        .into_iter()
        .map(|model| provider_to_admin(model, callback.clone()))
        .collect::<Result<Vec<_>>>()?;
    Ok(CursorPage::new(
        items,
        page.total,
        page.limit,
        page.next_cursor,
    ))
}

/// Returns capability metadata for every provider kind registered in the
/// default external auth registry; backs the admin "new provider" form.
pub fn list_provider_kinds() -> Vec<ExternalAuthProviderKindInfo> {
    default_registry()
        .descriptors()
        .into_iter()
        .map(descriptor_to_info)
        .collect()
}

/// Returns one provider in admin form; reports not found when the provider
/// uses a kind that has no registered driver.
pub async fn get_admin_provider(
    state: &impl SharedRuntimeState,
    origin: &RequestOrigin,
    id: i64,
) -> Result<AdminExternalAuthProviderInfo> {
    let provider = registered_provider(state.writer_db(), id).await?;
    provider_to_admin(provider, callback_url(state, origin))
}

async fn registered_provider(
    db: &impl ConnectionTrait,
    id: i64,
) -> Result<external_auth_provider::Model> {
    let provider = find_provider_row(db, id).await?;
    if !default_registry().contains(provider.provider_kind.into()) {
        return Err(provider_not_found(id));
    }
    Ok(provider)
}

/// Loads the provider row by id, reporting a missing row with the
/// domain-specific `external_auth.provider_not_found` code.
pub(super) async fn find_provider_row(
    db: &impl ConnectionTrait,
    id: i64,
) -> Result<external_auth_provider::Model> {
    external_auth_provider_repo::find_by_id(db, id)
        .await
        .map_err(|error| {
            if error.api_error_code() == AsterErrorCode::NotFound {
                provider_not_found(id)
            } else {
                error
            }
        })
}

fn provider_not_found(id: i64) -> AsterError {
    AsterError::record_not_found_code(
        AsterErrorCode::ExternalAuthProviderNotFound,
        format!("external auth provider #{id}"),
    )
}

/// Creates a provider row from the admin input: generates a unique random
/// key, normalizes endpoints/claims/scopes, applies per-kind defaults for
/// optional flags, and returns the stored provider in admin form.
pub async fn create_provider(
    state: &impl SharedRuntimeState,
    origin: &RequestOrigin,
    input: CreateExternalAuthProviderInput,
) -> Result<AdminExternalAuthProviderInfo> {
    let descriptor = default_registry()
        .descriptor_for(input.provider_kind.into())
        .map_err(AsterError::from)?;
    let key =
        aster_forge_utils::id::new_best_effort_uuid("external auth provider key", |candidate| {
            let db = state.writer_db();
            let provider_kind = input.provider_kind;
            async move {
                let candidate_key = candidate.to_string();
                external_auth_provider_repo::find_by_kind_key(db, provider_kind, &candidate_key)
                    .await
                    .map(|provider| provider.is_some())
            }
        })
        .await?
        .to_string();
    let provider_kind = input.provider_kind;
    let legacy_issuer_url = input.issuer_url.clone();
    let display_name = normalize_required(&input.display_name, "display_name", 128)?;
    let icon_url = normalize_icon_url_input(input.icon_url)?;
    let options = normalize_provider_options_from_create(provider_kind, input.options)?;
    let issuer_url = normalize_provider_issuer_url_input(
        provider_kind,
        legacy_issuer_url,
        descriptor.requirement(ProviderEndpoint::Issuer),
        false,
    )?;
    let authorization_url = forge_normalize::normalize_manual_endpoint_input(
        input.authorization_url,
        "authorization_url",
        descriptor.requirement(ProviderEndpoint::Authorization),
        EXTERNAL_AUTH_URL_MAX_LEN,
    )?;
    let token_url = forge_normalize::normalize_manual_endpoint_input(
        input.token_url,
        "token_url",
        descriptor.requirement(ProviderEndpoint::Token),
        EXTERNAL_AUTH_URL_MAX_LEN,
    )?;
    let userinfo_url = forge_normalize::normalize_manual_endpoint_input(
        input.userinfo_url,
        "userinfo_url",
        descriptor.requirement(ProviderEndpoint::Userinfo),
        EXTERNAL_AUTH_URL_MAX_LEN,
    )?;
    let client_id = normalize_required(&input.client_id, "client_id", 512)?;
    let scopes = normalize_scopes_with_default(
        input.scopes.as_deref(),
        descriptor.default_scopes,
        descriptor.protocol.into(),
    )?;
    let allowed_domains = normalize_allowed_domains(input.allowed_domains)?;
    // No lock: it stamps a new row no other transaction holds.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    let model = external_auth_provider::ActiveModel {
        key: Set(key),
        display_name: Set(display_name),
        icon_url: Set(icon_url),
        provider_kind: Set(provider_kind),
        protocol: Set(descriptor.protocol.into()),
        options: Set(serialize_options(&options)?),
        issuer_url: Set(issuer_url),
        authorization_url: Set(authorization_url),
        token_url: Set(token_url),
        userinfo_url: Set(userinfo_url),
        client_id: Set(client_id),
        sealed_client_secret: Set(None),
        scopes: Set(scopes),
        enabled: Set(input.enabled.unwrap_or(true)),
        account_creation: Set(input
            .account_creation
            .unwrap_or(ExternalAuthAccountCreation::AfterMailConfirmation)),
        subject_claim: Set(normalize_optional_claim(
            input.subject_claim,
            "subject_claim",
        )?),
        username_claim: Set(normalize_optional_claim(
            input.username_claim,
            "username_claim",
        )?),
        display_name_claim: Set(normalize_optional_claim(
            input.display_name_claim,
            "display_name_claim",
        )?),
        email_claim: Set(normalize_optional_claim(input.email_claim, "email_claim")?),
        email_verified_claim: Set(normalize_optional_claim(
            input.email_verified_claim,
            "email_verified_claim",
        )?),
        groups_claim: Set(normalize_optional_claim(
            input.groups_claim,
            "groups_claim",
        )?),
        avatar_url_claim: Set(normalize_optional_claim(
            input.avatar_url_claim,
            "avatar_url_claim",
        )?),
        allowed_domains: Set(allowed_domains),
        authoritative_domains: Set(normalize_allowed_domains(input.authoritative_domains)?),
        trusted_tenant: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    let client_secret = normalize_secret_create(input.client_secret);
    let keys = state.config().secrets.keys();
    let provider = with_transaction(state.writer_db(), async |txn| {
        let provider = external_auth_provider_repo::create(txn, model).await?;
        // The envelope is bound to the provider's id, so it is written once the row has one.
        let mut sealed = provider.clone().into_active_model();
        if let Some(secret) = client_secret {
            sealed.sealed_client_secret = Set(Some(seal(&keys, provider.id, &secret)?));
        }
        if let Some(tenant) = input.trusted_tenant.as_deref() {
            sealed.trusted_tenant =
                Set(Some(trusted_tenant(&provider, tenant)?.as_str().to_owned()));
        }
        if sealed.is_changed() {
            return external_auth_provider_repo::update(txn, sealed).await;
        }
        Ok(provider)
    })
    .await?;
    let created = provider_to_admin(provider, callback_url(state, origin))?;
    tracing::debug!(provider_id = created.id, "external auth provider created");
    Ok(created)
}

/// `secret` sealed for the provider `provider_id`.
fn seal(
    keys: &aster_yggdrasil_migration::secrets::SecretKeys,
    provider_id: i64,
    secret: &str,
) -> Result<String> {
    keys.seal(
        &aster_yggdrasil_migration::secrets::SealedSecretSubject::ProviderClientSecret {
            provider_id,
        },
        secret,
    )
    .map_err(|error| {
        AsterError::internal_error(format!(
            "sealing the client secret of external sign-in provider #{provider_id} failed: {error}"
        ))
    })
}

/// Applies a partial update to a provider. Absent fields keep their stored
/// value; `NullablePatch` fields additionally distinguish clearing (`null`)
/// from omission. Secret updates honor the redacted placeholder.
pub async fn update_provider(
    state: &impl SharedRuntimeState,
    origin: &RequestOrigin,
    id: i64,
    input: UpdateExternalAuthProviderInput,
) -> Result<AdminExternalAuthProviderInfo> {
    let existing = registered_provider(state.writer_db(), id).await?;
    let descriptor = default_registry()
        .descriptor_for(existing.provider_kind.into())
        .map_err(AsterError::from)?;
    let mut active = existing.clone().into_active_model();
    if let Some(display_name) = input.display_name {
        active.display_name = Set(normalize_required(&display_name, "display_name", 128)?);
    }
    if let Some(icon_url) = input.icon_url.into_option() {
        active.icon_url = Set(normalize_icon_url_input(icon_url)?);
    }
    if let Some(issuer_url) = input.issuer_url.into_option() {
        active.issuer_url = Set(normalize_provider_issuer_url_input(
            existing.provider_kind,
            issuer_url,
            descriptor.requirement(ProviderEndpoint::Issuer),
            false,
        )?);
    }
    if let Some(options) = input.options {
        let options = normalize_provider_options(existing.provider_kind, options)?;
        active.options = Set(serialize_options(&options)?);
        if existing.provider_kind == ExternalAuthProviderKind::Microsoft {
            active.issuer_url = Set(None);
        }
    }
    if let Some(authorization_url) = input.authorization_url.into_option() {
        active.authorization_url = Set(forge_normalize::normalize_manual_endpoint_input(
            authorization_url,
            "authorization_url",
            descriptor.requirement(ProviderEndpoint::Authorization),
            EXTERNAL_AUTH_URL_MAX_LEN,
        )?);
    }
    if let Some(token_url) = input.token_url.into_option() {
        active.token_url = Set(forge_normalize::normalize_manual_endpoint_input(
            token_url,
            "token_url",
            descriptor.requirement(ProviderEndpoint::Token),
            EXTERNAL_AUTH_URL_MAX_LEN,
        )?);
    }
    if let Some(userinfo_url) = input.userinfo_url.into_option() {
        active.userinfo_url = Set(forge_normalize::normalize_manual_endpoint_input(
            userinfo_url,
            "userinfo_url",
            descriptor.requirement(ProviderEndpoint::Userinfo),
            EXTERNAL_AUTH_URL_MAX_LEN,
        )?);
    }
    if let Some(client_id) = input.client_id {
        active.client_id = Set(normalize_required(&client_id, "client_id", 512)?);
    }
    match secret_change(input.client_secret) {
        SecretChange::Keep => {}
        SecretChange::Clear => active.sealed_client_secret = Set(None),
        SecretChange::Replace(secret) => {
            let keys = state.config().secrets.keys();
            active.sealed_client_secret = Set(Some(seal(&keys, existing.id, &secret)?));
        }
    }
    if let Some(scopes) = input.scopes {
        active.scopes = Set(normalize_scopes(Some(&scopes), existing.protocol)?);
    }
    if let Some(enabled) = input.enabled {
        active.enabled = Set(enabled);
    }
    if let Some(value) = input.account_creation {
        active.account_creation = Set(value);
    }
    if let Some(value) = input.subject_claim.into_option() {
        active.subject_claim = Set(normalize_optional_claim(value, "subject_claim")?);
    }
    if let Some(value) = input.username_claim.into_option() {
        active.username_claim = Set(normalize_optional_claim(value, "username_claim")?);
    }
    if let Some(value) = input.display_name_claim.into_option() {
        active.display_name_claim = Set(normalize_optional_claim(value, "display_name_claim")?);
    }
    if let Some(value) = input.email_claim.into_option() {
        active.email_claim = Set(normalize_optional_claim(value, "email_claim")?);
    }
    if let Some(value) = input.email_verified_claim.into_option() {
        active.email_verified_claim = Set(normalize_optional_claim(value, "email_verified_claim")?);
    }
    if let Some(value) = input.groups_claim.into_option() {
        active.groups_claim = Set(normalize_optional_claim(value, "groups_claim")?);
    }
    if let Some(value) = input.avatar_url_claim.into_option() {
        active.avatar_url_claim = Set(normalize_optional_claim(value, "avatar_url_claim")?);
    }
    if let Some(value) = input.allowed_domains.into_option() {
        active.allowed_domains = Set(normalize_allowed_domains(value)?);
    }
    if let Some(value) = input.authoritative_domains.into_option() {
        active.authoritative_domains = Set(normalize_allowed_domains(value)?);
    }
    if let Some(value) = input.trusted_tenant.into_option() {
        active.trusted_tenant = Set(value);
    }
    // The trusted tenant must fit the provider as it is after this change (its kind and
    // configured tenant), whichever of them changed.
    let changed = active.clone().try_into_model().map_err(AsterError::from)?;
    if let Some(tenant) = changed.trusted_tenant.as_deref() {
        active.trusted_tenant = Set(Some(trusted_tenant(&changed, tenant)?.as_str().to_owned()));
    }
    // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
    active.updated_at = Set(state
        .clock()
        .now_unlocked(WaitBound::RowLocksOf("an external sign-in provider update"))?);

    let provider = external_auth_provider_repo::update(state.writer_db(), active).await?;
    let updated = provider_to_admin(provider, callback_url(state, origin))?;
    tracing::debug!(provider_id = updated.id, "external auth provider updated");
    Ok(updated)
}

/// Deletes a provider and its linked identities under the acting administrator's live session.
/// Returns the redacted provider for the post-commit audit, without a callback URL.
///
/// # Errors
/// An ended session, a lost administrator role, a missing or unsupported provider, or a store error.
pub async fn delete_provider(
    state: &impl SharedRuntimeState,
    by: &SessionProof,
    id: i64,
) -> Result<AdminExternalAuthProviderInfo> {
    let kernel = state.accounts();
    let deleted = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<_> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, by, Recency::Any)
                .await?
            else {
                return Err(AsterError::auth_unauthorized_code(
                    AsterErrorCode::AuthSignInAgain,
                    "sign in again to delete a provider",
                ));
            };
            // RequireAdmin ran before the transaction. Role changes take this same account lock.
            let txn = held.held().auth().transaction();
            if !crate::services::user::role_in(&txn, by.account())
                .await?
                .is_admin()
            {
                return Err(AsterError::auth_admin_required("admin role required"));
            }
            let provider = provider_to_admin(registered_provider(&txn, id).await?, None)?;
            // Forge deletes the provider through the hook first, then its identities, even if
            // a concurrent delete won. Let that cleanup commit before reporting a missing row.
            let found = kernel
                .external()
                .delete_provider_in(held, ProviderId::new(id))
                .await?;
            Ok(found.then_some(provider))
        },
    )
    .await?;
    let deleted = deleted.ok_or_else(|| {
        AsterError::record_not_found_code(
            AsterErrorCode::ExternalAuthProviderNotFound,
            format!("external auth provider #{id}"),
        )
    })?;
    tracing::debug!(provider_id = deleted.id, "external auth provider deleted");
    Ok(deleted)
}

/// Runs the provider driver's connectivity test against the stored
/// configuration (discovery, endpoints, JWKS) and records `updated_at` for
/// the provider row to track the last successful admin interaction.
pub async fn test_provider(
    state: &impl SharedRuntimeState,
    id: i64,
) -> Result<ExternalAuthProviderTestResult> {
    let provider = find_provider_row(state.writer_db(), id).await?;
    let result = default_registry()
        .get_driver(provider.provider_kind.into())
        .map_err(AsterError::from)?
        .test_provider(&driver_config(state.config(), &provider)?)
        .await
        .map_err(AsterError::from)?;
    external_auth_provider_repo::touch_updated_at(
        state.writer_db(),
        id,
        // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
        state
            .clock()
            .now_unlocked(WaitBound::RowLocksOf("an external sign-in provider update"))?,
    )
    .await?;
    tracing::debug!(provider_id = id, "external auth provider tested");
    Ok(map_driver_test_result(result))
}

/// Runs the same connectivity test as [`test_provider`], but against an
/// unsaved draft configuration supplied by the admin; nothing is persisted.
pub async fn test_provider_params(
    _state: &impl SharedRuntimeState,
    input: ExternalAuthProviderTestParamsInput,
) -> Result<ExternalAuthProviderTestResult> {
    let provider = external_auth_provider_config_from_test_params(input)?;
    let result = default_registry()
        .get_driver(provider.provider_kind)
        .map_err(AsterError::from)?
        .test_provider(&provider)
        .await
        .map_err(AsterError::from)?;
    tracing::debug!("external auth provider draft tested");
    Ok(map_driver_test_result(result))
}
