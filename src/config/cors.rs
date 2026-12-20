//! Runtime CORS settings: the origin list, the credentials switch and the preflight cache age,
//! built into Forge's [`RuntimeCorsPolicy`](aster_forge_middleware::cors::RuntimeCorsPolicy).

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use aster_forge_config::system::{
    ConfigReadError, ConfigValueType, SettingValue, SyncConfigSnapshot,
};
use aster_forge_middleware::cors::{CorsAllowedOrigins, RuntimeCorsPolicy};
use aster_forge_utils::setting::{Bounded, NonNegative};
use aster_forge_utils::url::OriginWildcard;

use crate::config::definitions::{CONFIG_CATEGORY_NETWORK_CORS, Product};
use crate::config::setting_error::{SettingValueError, SettingValueProblem};
use crate::config::site_url::PUBLIC_SITE_URL;

aster_forge_config::define_config_group! {
    /// The CORS settings.
    pub group Cors: ConfigGroup<Product>;
    /// Enable runtime CORS handling for cross-origin browser requests.
    pub const CORS_ENABLED: bool = ("cors_enabled", || false)
        .i18n("settings_item_cors_enabled_label", "settings_item_cors_enabled_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Enable runtime CORS handling for cross-origin browser requests");
    /// Comma-separated CORS origin whitelist.
    pub const CORS_ALLOWED_ORIGINS: CorsOrigins = ("cors_allowed_origins", CorsOrigins::default)
        .i18n("settings_item_cors_allowed_origins_label", "settings_item_cors_allowed_origins_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Comma-separated CORS origin whitelist");
    /// Whether CORS responses include Access-Control-Allow-Credentials.
    pub const CORS_ALLOW_CREDENTIALS: bool = ("cors_allow_credentials", || false)
        .i18n("settings_item_cors_allow_credentials_label", "settings_item_cors_allow_credentials_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Whether CORS responses include Access-Control-Allow-Credentials");
    /// CORS preflight cache duration in seconds.
    pub const CORS_MAX_AGE_SECS: Bounded<NonNegative> = ("cors_max_age_secs", Bounded::new::<3600>)
        .i18n("settings_item_cors_max_age_secs_label", "settings_item_cors_max_age_secs_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("CORS preflight cache duration in seconds");
}

/// The name of `cors_allowed_origins` in a refusal.
const ORIGINS_SETTING: &str = "cors_allowed_origins";

/// The origins CORS admits: a comma-separated list of http(s) origins, `*` alone for every
/// origin, or empty for none. Stored normalized: origins lower-cased, sorted and deduplicated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorsOrigins(CorsAllowedOrigins);

impl CorsOrigins {
    /// The policy shape.
    #[must_use]
    pub const fn allowed(&self) -> &CorsAllowedOrigins {
        &self.0
    }
}

impl Default for CorsOrigins {
    fn default() -> Self {
        Self(CorsAllowedOrigins::None)
    }
}

impl FromStr for CorsOrigins {
    type Err = SettingValueError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let refuse = |problem| SettingValueError::new(ORIGINS_SETTING, problem);
        let mut origins = BTreeSet::new();
        let mut wildcard = false;
        for (index, origin) in value.split(',').map(str::trim).enumerate() {
            if origin.is_empty() {
                continue;
            }
            let normalized =
                aster_forge_utils::url::normalize_origin(origin, OriginWildcard::Allowed)
                    .map_err(|_| refuse(SettingValueProblem::InvalidOrigin { index }))?;
            if normalized == "*" {
                wildcard = true;
            } else {
                origins.insert(normalized);
            }
        }
        match (wildcard, origins.is_empty()) {
            (true, false) => Err(refuse(SettingValueProblem::WildcardWithOrigins)),
            (true, true) => Ok(Self(CorsAllowedOrigins::Any)),
            (false, true) => Ok(Self(CorsAllowedOrigins::None)),
            (false, false) => Ok(Self(CorsAllowedOrigins::List(
                origins.into_iter().collect(),
            ))),
        }
    }
}

impl fmt::Display for CorsOrigins {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            CorsAllowedOrigins::None => Ok(()),
            CorsAllowedOrigins::Any => formatter.write_str("*"),
            CorsAllowedOrigins::List(origins) => formatter.write_str(&origins.join(",")),
        }
    }
}

impl SettingValue for CorsOrigins {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::String;
}

/// The CORS policy the stored settings give. Disabled CORS admits no origin. A stored `*` with
/// credentials is refused: the combination is valid key by key but leaks credentials to every
/// origin together, so Forge's own policy validation fails the configuration change instead of
/// serving it silently (the write check the local guards used to do is the kernel's now). The
/// configured public site origins pass as the site's own pages, whatever the policy.
///
/// # Errors
/// Returns the [`ConfigReadError`] of a stored value that does not parse, or a refusal of the
/// stored `*`-with-credentials combination.
pub fn build_cors_policy(
    values: &SyncConfigSnapshot<Product>,
) -> Result<RuntimeCorsPolicy, ConfigReadError> {
    let max_age_secs = u64::from(CORS_MAX_AGE_SECS.read(values)?);
    let public_origins = PUBLIC_SITE_URL.read(values)?;
    if !CORS_ENABLED.read(values)? {
        return Ok(RuntimeCorsPolicy {
            enabled: false,
            allowed_origins: CorsAllowedOrigins::None,
            allow_credentials: false,
            max_age_secs,
            public_origins,
        });
    }
    let CorsOrigins(allowed_origins) = CORS_ALLOWED_ORIGINS.read(values)?;
    let allow_credentials = CORS_ALLOW_CREDENTIALS.read(values)?;
    let policy = RuntimeCorsPolicy {
        enabled: true,
        allowed_origins,
        allow_credentials,
        max_age_secs,
        public_origins,
    };
    policy
        .validate()
        .map_err(|error| ConfigReadError::refused(CORS_ALLOW_CREDENTIALS.key(), error))?;
    Ok(policy)
}

#[cfg(test)]
mod tests;
