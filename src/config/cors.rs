//! Runtime CORS settings: the origin list, the credentials switch and the preflight cache age,
//! built into Forge's [`RuntimeCorsPolicy`](aster_forge_middleware::cors::RuntimeCorsPolicy).

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use aster_forge_config::ConfigCoreError;
use aster_forge_config::ConfigValueProblem;
use aster_forge_config::system::{
    ConfigReadError, ConfigValueLookup, ConfigValueType, SettingValue, StringList,
    SyncConfigSnapshot,
};
use aster_forge_middleware::cors::{
    CorsAllowedOrigins, CorsCredentials, CorsGrant, RuntimeCorsPolicy,
};
use aster_forge_utils::setting::{Bounded, NonNegative};
use aster_forge_utils::url::{OriginWildcard, normalize_origin_with_additional_schemes};

use crate::config::definitions::{CONFIG_CATEGORY_NETWORK_CORS, Product};
use crate::config::setting_error::{SettingValueError, SettingValueProblem};
use crate::config::site_url::PUBLIC_SITE_URL;

/// Browser extension origins CORS accepts besides HTTP(S) sites.
pub(crate) const BROWSER_EXTENSION_ORIGIN_SCHEMES: &[&str] =
    &["chrome-extension", "moz-extension", "safari-web-extension"];

aster_forge_config::define_config_group! {
    /// The CORS settings.
    pub group Cors: ConfigGroup<Product>;
    /// Enable runtime CORS handling for cross-origin browser requests.
    pub const CORS_ENABLED: bool = ("cors_enabled", || false)
        .i18n("settings_item_cors_enabled_label", "settings_item_cors_enabled_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Enable runtime CORS handling for cross-origin browser requests");
    /// JSON array of allowed CORS origins.
    pub const CORS_ALLOWED_ORIGINS: CorsOrigins = ("cors_allowed_origins", CorsOrigins::default)
        .i18n("settings_item_cors_allowed_origins_label", "settings_item_cors_allowed_origins_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("JSON array of allowed CORS origins")
        .validated_with(check_origins_against_credentials);
    /// Whether CORS responses include Access-Control-Allow-Credentials.
    pub const CORS_ALLOW_CREDENTIALS: bool = ("cors_allow_credentials", || false)
        .i18n("settings_item_cors_allow_credentials_label", "settings_item_cors_allow_credentials_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Whether CORS responses include Access-Control-Allow-Credentials")
        .validated_with(check_credentials_against_origins);
    /// CORS preflight cache duration in seconds.
    pub const CORS_MAX_AGE_SECS: Bounded<NonNegative> = ("cors_max_age_secs", Bounded::new::<3600>)
        .i18n("settings_item_cors_max_age_secs_label", "settings_item_cors_max_age_secs_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("CORS preflight cache duration in seconds");
}

/// The name of `cors_allowed_origins` in a refusal.
const ORIGINS_SETTING: &str = "cors_allowed_origins";

/// The origins CORS admits: a JSON array of http(s) or browser extension origins, `["*"]` for
/// every origin, or `[]` for none. Stored normalized: origins lower-cased, sorted and
/// deduplicated.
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
        let entries = value
            .parse::<StringList>()
            .map_err(|problem| refuse(SettingValueProblem::Shape(problem)))?
            .0;
        let mut origins = BTreeSet::new();
        let mut wildcard = false;
        for (index, entry) in entries.iter().enumerate() {
            let origin = entry.trim();
            if origin.is_empty() {
                continue;
            }
            let normalized = normalize_origin_with_additional_schemes(
                origin,
                OriginWildcard::Allowed,
                BROWSER_EXTENSION_ORIGIN_SCHEMES,
            )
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
        let origins: Vec<&str> = match &self.0 {
            CorsAllowedOrigins::None => Vec::new(),
            CorsAllowedOrigins::Any => vec!["*"],
            CorsAllowedOrigins::List(origins) => origins.iter().map(String::as_str).collect(),
        };
        let json = serde_json::to_string(&origins).map_err(|_| fmt::Error)?;
        formatter.write_str(&json)
    }
}

impl SettingValue for CorsOrigins {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringArray;
}

/// The write checks of `cors_allowed_origins` and `cors_allow_credentials`: the
/// wildcard-with-credentials combination is refused at the admin API with an
/// immediate, actionable error. Each key checks its own new value against the
/// stored sibling. The predicate itself lives once, in the kernel's
/// [`RuntimeCorsPolicy::validate`]; the shared helper builds the policy the
/// pair would form and delegates to it. Deliberately independent of
/// `cors_enabled`: a combination that is stored while CORS is off would
/// otherwise silently swallow the day the switch is turned on (the build
/// refuses, the last good policy keeps serving).
///
/// # Errors
/// Returns a [`ConfigCoreError`] when the combination would leak credentials to every origin.
pub fn check_credentials_against_origins(
    lookup: &dyn ConfigValueLookup<Product>,
    key: &str,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    let allow_credentials = normalized_value
        .parse::<bool>()
        .map_err(|_| ConfigCoreError::invalid_value_of(key, ConfigValueProblem::NotBoolean))?;
    let origins = read_sibling(lookup, &CORS_ALLOWED_ORIGINS)?;
    refuse_wildcard_with_credentials(key, &origins, allow_credentials)
}

/// The write check of `cors_allowed_origins`; see
/// [`check_credentials_against_origins`] for the rule and its layers.
///
/// # Errors
/// Returns a [`ConfigCoreError`] when the combination would leak credentials to every origin.
pub fn check_origins_against_credentials(
    lookup: &dyn ConfigValueLookup<Product>,
    key: &str,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    let origins = normalized_value
        .parse::<CorsOrigins>()
        .map_err(|error| ConfigCoreError::rejected_value(key, error))?;
    let allow_credentials = read_sibling(lookup, &CORS_ALLOW_CREDENTIALS)?;
    refuse_wildcard_with_credentials(key, &origins, allow_credentials)
}

fn read_sibling<T: SettingValue>(
    lookup: &dyn ConfigValueLookup<Product>,
    key: &aster_forge_config::system::ConfigKey<T, Product>,
) -> aster_forge_config::Result<T> {
    // `ConfigReadError` keeps its key as the core's `InvalidTypedValue`.
    key.read(lookup).map_err(ConfigCoreError::from)
}

/// Builds the policy the pair forms — as if CORS were enabled — and hands the
/// judgment to the kernel's own validation, so the refusal text is the
/// kernel's and the predicate is not written twice.
fn refuse_wildcard_with_credentials(
    key: &str,
    origins: &CorsOrigins,
    allow_credentials: bool,
) -> aster_forge_config::Result<()> {
    let CorsOrigins(allowed_origins) = origins;
    let credentials = if allow_credentials {
        CorsCredentials::Allowed
    } else {
        CorsCredentials::Refused
    };
    CorsGrant::new(allowed_origins.clone(), credentials)
        .map_err(|error| ConfigCoreError::rejected_value(key, error))
        .map(|_| ())
}

/// The CORS policy the stored settings give. Disabled CORS admits no origin. A stored `*` with
/// credentials is refused twice over: the write check rejects the combination at the admin API
/// (immediate, actionable), and the kernel's own policy validation refuses the configuration
/// change at build time — so a combination that reaches the store by bypassing the write path
/// never serves either (the last good policy stays in use; startup refuses). The configured
/// public site origins pass as the site's own pages, whatever the policy.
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
            grant: CorsGrant::Disabled,
            max_age_secs,
            public_origins,
        });
    }
    let CorsOrigins(allowed_origins) = CORS_ALLOWED_ORIGINS.read(values)?;
    let grant = CorsGrant::new(
        allowed_origins,
        if CORS_ALLOW_CREDENTIALS.read(values)? {
            CorsCredentials::Allowed
        } else {
            CorsCredentials::Refused
        },
    )
    .map_err(|error| ConfigReadError::refused(CORS_ALLOW_CREDENTIALS.key(), error))?;
    Ok(RuntimeCorsPolicy {
        grant,
        max_age_secs,
        public_origins,
    })
}

#[cfg(test)]
mod tests;
