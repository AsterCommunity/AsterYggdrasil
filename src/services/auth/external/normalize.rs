use crate::api::api_error_code::ApiErrorCode;
use crate::config::site_url;
use crate::errors::{Result, validation_error_with_code};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local;
use aster_forge_api::NullablePatch;
use aster_forge_external_auth::provider::normalize as forge_normalize;
use aster_yggdrasil_model::entities::external_auth_provider;
use aster_yggdrasil_model::types::external_auth::{ExternalAuthProtocol, ExternalAuthProviderKind};

use super::{
    DEFAULT_SCOPES, EXTERNAL_AUTH_IDENTITY_NAMESPACE_MAX_LEN, EXTERNAL_AUTH_URL_MAX_LEN,
    REDACTED_SECRET,
};

pub(super) fn parse_allowed_domains(raw: Option<&str>) -> Result<Vec<String>> {
    forge_normalize::parse_allowed_domains(raw).map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_key(value: &str) -> Result<String> {
    forge_normalize::normalize_provider_key(value).map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_required(
    value: &str,
    field: &'static str,
    max_len: usize,
) -> Result<String> {
    forge_normalize::normalize_required_field(value, field, max_len)
        .map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_optional_claim(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<String>> {
    forge_normalize::normalize_optional_claim(value, field).map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_secret_create(value: Option<String>) -> Option<String> {
    value
        .map(|secret| secret.trim().to_string())
        .filter(|secret| !secret.is_empty() && secret != REDACTED_SECRET)
}

/// What an update does to a provider's client secret.
pub(super) enum SecretChange {
    /// Absent, or the redacted placeholder the admin view shows: the stored secret stays.
    Keep,
    /// `null` or blank: no secret.
    Clear,
    /// A new secret, sealed before it is stored.
    Replace(String),
}

pub(super) fn secret_change(value: NullablePatch<String>) -> SecretChange {
    match value {
        NullablePatch::Absent => SecretChange::Keep,
        NullablePatch::Null => SecretChange::Clear,
        NullablePatch::Value(secret) => match secret.trim() {
            "" => SecretChange::Clear,
            REDACTED_SECRET => SecretChange::Keep,
            trimmed => SecretChange::Replace(trimmed.to_owned()),
        },
    }
}

pub(super) fn normalize_scopes_with_default(
    value: Option<&str>,
    default_scopes: &str,
    protocol: ExternalAuthProtocol,
) -> Result<String> {
    forge_normalize::normalize_scopes_with_default(value, default_scopes, protocol.into())
        .map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_scopes(
    value: Option<&str>,
    protocol: ExternalAuthProtocol,
) -> Result<String> {
    normalize_scopes_with_default(value, DEFAULT_SCOPES, protocol)
}

pub(super) fn normalize_icon_url_input(value: Option<String>) -> Result<Option<String>> {
    forge_normalize::normalize_icon_url_input(value, EXTERNAL_AUTH_URL_MAX_LEN)
        .map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_issuer_url_input(
    value: Option<String>,
    required: bool,
) -> Result<Option<String>> {
    forge_normalize::normalize_issuer_url_input(
        value,
        required,
        EXTERNAL_AUTH_IDENTITY_NAMESPACE_MAX_LEN,
    )
    .map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_manual_endpoint_input(
    value: Option<String>,
    field: &'static str,
    required: bool,
    supported: bool,
) -> Result<Option<String>> {
    forge_normalize::normalize_manual_endpoint_input(
        value,
        field,
        required,
        supported,
        EXTERNAL_AUTH_URL_MAX_LEN,
    )
    .map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_allowed_domains(value: Option<Vec<String>>) -> Result<Option<String>> {
    forge_normalize::normalize_allowed_domains(value).map_err(crate::errors::AsterError::from)
}

pub(super) fn state_hash(state: &str) -> String {
    forge_normalize::state_hash(state)
}

pub(super) fn token_hash(token: &str) -> String {
    forge_normalize::token_hash(token)
}

/// Where a completed external login lands when the flow carried no explicit
/// return path: the app home.
pub(super) fn default_return_path() -> String {
    crate::config::frontend::app_path("/")
}

/// Normalizes a client-supplied return path; a missing or blank one becomes
/// the app home (Forge's own default would be `/`, the landing page).
pub(super) fn normalize_return_path(value: Option<&str>) -> Result<String> {
    if value.map(str::trim).is_none_or(str::is_empty) {
        return Ok(default_return_path());
    }
    forge_normalize::normalize_return_path(value, EXTERNAL_AUTH_URL_MAX_LEN)
        .map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_flow_token(value: &str) -> Result<String> {
    forge_normalize::normalize_flow_token(value, 128).map_err(crate::errors::AsterError::from)
}

pub(super) fn normalize_email_for_external_auth(value: &str) -> Result<String> {
    let email = value.trim().to_string();
    local::validate_email(&email)?;
    Ok(email)
}

fn callback_path(provider_kind: ExternalAuthProviderKind, provider_key: &str) -> String {
    format!(
        "/api/v1/auth/external-auth/{}/{provider_key}/callback",
        provider_kind.as_str()
    )
}

/// Builds the absolute OAuth2 redirect URI for a provider callback from the
/// request's scheme and host, falling back to the configured public site URL.
/// Fails when the resulting URI would be relative.
pub fn callback_redirect_uri(
    state: &impl SharedRuntimeState,
    req: &actix_web::HttpRequest,
    provider_kind: ExternalAuthProviderKind,
    provider_key: &str,
) -> Result<String> {
    let conn = req.connection_info();
    let scheme = conn.scheme();
    let host = conn.host();
    let path = callback_path(provider_kind, provider_key);
    let uri = site_url::public_app_url_for_request(state.runtime_config(), &path, scheme, host)
        .ok_or_else(|| {
            validation_error_with_code(
                ApiErrorCode::ExternalAuthCallbackRedirectUriRequired,
                "cannot build external auth callback redirect URI; configure public_site_url",
            )
        })?;
    if uri.starts_with('/') {
        return Err(validation_error_with_code(
            ApiErrorCode::ExternalAuthCallbackRedirectUriRequired,
            "external auth callback redirect URI must be absolute; configure public_site_url",
        ));
    }
    Ok(uri)
}

pub(super) fn email_domain_allowed(
    provider: &external_auth_provider::Model,
    email: &str,
) -> Result<bool> {
    forge_normalize::email_domain_allowed(provider.allowed_domains.as_deref(), email)
        .map_err(crate::errors::AsterError::from)
}

#[cfg(test)]
mod tests {
    use super::default_return_path;

    #[test]
    fn default_return_path_is_the_app_home() {
        assert_eq!(default_return_path(), "/app");
    }

    #[test]
    fn missing_or_blank_return_paths_default_to_the_app_home() {
        assert_eq!(super::normalize_return_path(None).unwrap(), "/app");
        assert_eq!(super::normalize_return_path(Some("  ")).unwrap(), "/app");
        assert_eq!(
            super::normalize_return_path(Some("/app/account")).unwrap(),
            "/app/account"
        );
        assert!(super::normalize_return_path(Some("//evil.example")).is_err());
    }
}
