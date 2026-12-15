use crate::api::error_code::AsterErrorCode;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use aster_forge_api::NullablePatch;
use aster_forge_external_auth::provider::normalize as forge_normalize;
use aster_forge_utils::url::RequestOrigin;
use aster_yggdrasil_model::types::external_auth::{ExternalAuthProtocol, ExternalAuthProviderKind};

use super::{DEFAULT_SCOPES, EXTERNAL_AUTH_URL_MAX_LEN, REDACTED_SECRET};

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

pub(super) fn normalize_allowed_domains(value: Option<Vec<String>>) -> Result<Option<String>> {
    forge_normalize::normalize_allowed_domains(value).map_err(crate::errors::AsterError::from)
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

fn callback_path(provider_kind: ExternalAuthProviderKind, provider_key: &str) -> String {
    format!(
        "/api/v1/auth/external-auth/{}/{provider_key}/callback",
        provider_kind.as_str()
    )
}

/// The absolute OAuth2 redirect URI of a provider's callback: the configured public origin the
/// request came in on (the first one for any other host), joined with the callback path. Never
/// built from the request's `Host` or forwarded headers.
///
/// # Errors
///
/// [`AsterErrorCode::ExternalAuthCallbackRedirectUriRequired`] while no public origin is
/// configured.
pub fn callback_redirect_uri(
    state: &impl SharedRuntimeState,
    origin: &RequestOrigin,
    provider_kind: ExternalAuthProviderKind,
    provider_key: &str,
) -> Result<String> {
    let public = state
        .runtime_config()
        .public_site_origins()
        .for_request(origin)
        .ok_or_else(|| {
            AsterError::validation_error_code(
                AsterErrorCode::ExternalAuthCallbackRedirectUriRequired,
                "cannot build external auth callback redirect URI; configure public_site_url",
            )
        })?;
    Ok(aster_forge_utils::url::join_origin_and_path(
        public.as_str(),
        &callback_path(provider_kind, provider_key),
    ))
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
