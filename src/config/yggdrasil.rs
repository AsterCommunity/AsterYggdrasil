//! Runtime Yggdrasil protocol settings: authlib-injector metadata, launcher token budgets,
//! texture limits, the texture domain whitelist and the texture signing keys.

use std::fmt;
use std::str::FromStr;

use aster_forge_auth::sessions::BearerSessions;
use aster_forge_auth::tokens::TokenLifetime;
use aster_forge_config::ConfigValueProblem;
use aster_forge_config::system::{
    ConfigReadError, ConfigValueLookup, ConfigValueType, SealedSecret, SettingValue, StringList,
    SyncConfigSnapshot, parse_single_string_enum_selection,
};
use aster_forge_utils::setting::{Bounded, Bounds, CountBounds, Positive, SettingError, Switch};
use aster_forge_utils::url::HttpBaseUrlOptions;
use rsa::PublicKey;
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs8::DecodePublicKey;
use url::Url;

use crate::config::definitions::{
    CONFIG_CATEGORY_YGGDRASIL_AUTH, CONFIG_CATEGORY_YGGDRASIL_METADATA,
    CONFIG_CATEGORY_YGGDRASIL_SIGNING, CONFIG_CATEGORY_YGGDRASIL_TEXTURES, Product,
};
use crate::config::setting_error::{SettingValueError, SettingValueProblem};
use crate::config::site_url::{self, PUBLIC_SITE_URL};

aster_forge_config::define_config_group! {
    /// The Yggdrasil protocol settings.
    pub group Yggdrasil: ConfigGroup<Product>;
    /// Server name exposed in authlib-injector metadata.
    pub const YGGDRASIL_SERVER_NAME: String = ("yggdrasil_server_name", || DEFAULT_YGGDRASIL_SERVER_NAME.to_owned())
        .i18n("settings_item_yggdrasil_server_name_label", "settings_item_yggdrasil_server_name_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_METADATA)
        .described("Server name exposed in authlib-injector metadata");
    /// Implementation name exposed in authlib-injector metadata.
    pub const YGGDRASIL_IMPLEMENTATION_NAME: String = ("yggdrasil_implementation_name", || DEFAULT_YGGDRASIL_IMPLEMENTATION_NAME.to_owned())
        .i18n("settings_item_yggdrasil_implementation_name_label", "settings_item_yggdrasil_implementation_name_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_METADATA)
        .described("Implementation name exposed in authlib-injector metadata");
    /// Allow launcher login using Minecraft profile names.
    pub const YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN: Switch = ("yggdrasil_allow_profile_name_login", || Switch::from(true))
        .i18n("settings_item_yggdrasil_allow_profile_name_login_label", "settings_item_yggdrasil_allow_profile_name_login_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_AUTH)
        .described("Allow launcher login using Minecraft profile names");
    /// Profile name validation rule shared by profile writes, lookups, and
    /// authlib-injector's `feature.username_check`.
    pub const YGGDRASIL_PROFILE_NAME_POLICY: ProfileNamePolicy = ("yggdrasil_profile_name_policy", || ProfileNamePolicy::Minecraft)
        .i18n("settings_item_yggdrasil_profile_name_policy_label", "settings_item_yggdrasil_profile_name_policy_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_AUTH)
        .described("Profile name validation rule shared by profile endpoints and authlib-injector metadata");
    /// Allow Minecraft profiles to upload skin textures.
    pub const YGGDRASIL_ALLOW_SKIN_UPLOAD: Switch = ("yggdrasil_allow_skin_upload", || Switch::from(true))
        .i18n("settings_item_yggdrasil_allow_skin_upload_label", "settings_item_yggdrasil_allow_skin_upload_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Allow Minecraft profiles to upload skin textures");
    /// Allow Minecraft profiles to upload cape textures.
    pub const YGGDRASIL_ALLOW_CAPE_UPLOAD: Switch = ("yggdrasil_allow_cape_upload", || Switch::from(true))
        .i18n("settings_item_yggdrasil_allow_cape_upload_label", "settings_item_yggdrasil_allow_cape_upload_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Allow Minecraft profiles to upload cape textures");
    /// Expose authlib-injector profile key support and serve Minecraft services player certificates.
    pub const YGGDRASIL_ENABLE_PROFILE_KEY: Switch = ("yggdrasil_enable_profile_key", || Switch::from(true))
        .i18n("settings_item_yggdrasil_enable_profile_key_label", "settings_item_yggdrasil_enable_profile_key_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_METADATA)
        .described("Expose authlib-injector profile key support and serve Minecraft services player certificates");
    /// Expose authlib-injector Minecraft services anti-feature policy endpoints.
    pub const YGGDRASIL_ENABLE_MOJANG_ANTI_FEATURES: Switch = ("yggdrasil_enable_mojang_anti_features", || Switch::from(true))
        .i18n("settings_item_yggdrasil_enable_mojang_anti_features_label", "settings_item_yggdrasil_enable_mojang_anti_features_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_METADATA)
        .described("Expose authlib-injector Minecraft services anti-feature policy endpoints");
    /// Launcher access token lifetime in days.
    pub const YGGDRASIL_TOKEN_TTL_DAYS: LauncherTokenDays = ("yggdrasil_token_ttl_days", LauncherTokenDays::new::<DEFAULT_YGGDRASIL_TOKEN_TTL_DAYS>)
        .i18n("settings_item_yggdrasil_token_ttl_days_label", "settings_item_yggdrasil_token_ttl_days_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_AUTH)
        .described("Launcher access token lifetime in days");
    /// Maximum active launcher tokens retained per user.
    pub const YGGDRASIL_MAX_ACTIVE_TOKENS: BearerSessions = ("yggdrasil_max_active_tokens", BearerSessions::new::<DEFAULT_YGGDRASIL_MAX_ACTIVE_TOKENS>)
        .i18n("settings_item_yggdrasil_max_active_tokens_label", "settings_item_yggdrasil_max_active_tokens_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_AUTH)
        .described("Maximum active launcher tokens retained per user");
    /// Maximum uploaded texture file size in bytes, enforced while streaming multipart data.
    pub const YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES: Bounded<Positive> = ("yggdrasil_max_texture_upload_bytes", Bounded::new::<DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES>)
        .i18n("settings_item_yggdrasil_max_texture_upload_bytes_label", "settings_item_yggdrasil_max_texture_upload_bytes_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Maximum uploaded texture file size in bytes, enforced while streaming multipart data");
    /// Maximum uploaded texture pixel count checked from PNG dimensions before full decode.
    pub const YGGDRASIL_MAX_TEXTURE_PIXELS: Bounded<Positive> = ("yggdrasil_max_texture_pixels", Bounded::new::<DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS>)
        .i18n("settings_item_yggdrasil_max_texture_pixels_label", "settings_item_yggdrasil_max_texture_pixels_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Maximum uploaded texture pixel count checked from PNG dimensions before full decode");
    /// Texture domain whitelist exposed in authlib-injector metadata.
    pub const YGGDRASIL_SKIN_DOMAINS: SkinDomains = ("yggdrasil_skin_domains", SkinDomains::built_in)
        .i18n("settings_item_yggdrasil_skin_domains_label", "settings_item_yggdrasil_skin_domains_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Texture domain whitelist exposed in authlib-injector metadata");
    /// Externally reachable base URL candidates used to build Yggdrasil texture URLs.
    pub const YGGDRASIL_PUBLIC_BASE_URL: PublicBaseUrls = ("yggdrasil_public_base_url", PublicBaseUrls::default)
        .i18n("settings_item_yggdrasil_public_base_url_label", "settings_item_yggdrasil_public_base_url_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Externally reachable base URL candidates used to build Yggdrasil texture URLs");
    /// Optional public object-storage or CDN base URL used for uploaded texture objects. When empty, texture URLs use the Yggdrasil API route.
    pub const YGGDRASIL_TEXTURE_PUBLIC_BASE_URL: TexturePublicBaseUrl = ("yggdrasil_texture_public_base_url", TexturePublicBaseUrl::default)
        .i18n("settings_item_yggdrasil_texture_public_base_url_label", "settings_item_yggdrasil_texture_public_base_url_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_TEXTURES)
        .described("Optional public object-storage or CDN base URL used for uploaded texture objects. When empty, texture URLs use the Yggdrasil API route");
    /// PEM public key exposed in authlib-injector metadata when no signing private key is configured; when a private key exists, metadata derives the public key from it.
    pub const YGGDRASIL_SIGNATURE_PUBLIC_KEY: SignaturePublicKeyPem = ("yggdrasil_signature_public_key", SignaturePublicKeyPem::default)
        .i18n("settings_item_yggdrasil_signature_public_key_label", "settings_item_yggdrasil_signature_public_key_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_SIGNING)
        .described("PEM public key exposed in authlib-injector metadata; startup and the rotate action keep it matching the signing private key");
    /// PEM RSA private key used to sign Yggdrasil texture properties, stored sealed with
    /// `secrets.master_key` (`SealedSetting::SignaturePrivateKey`) and opened only where texture
    /// properties are signed. Rotate via config action; new profile/hasJoined responses are signed
    /// with the current key.
    pub const YGGDRASIL_SIGNATURE_PRIVATE_KEY: SealedSecret = ("yggdrasil_signature_private_key", SealedSecret::default)
        .i18n("settings_item_yggdrasil_signature_private_key_label", "settings_item_yggdrasil_signature_private_key_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_SIGNING)
        .described("PEM RSA private key used to sign Yggdrasil texture properties (stored encrypted). Rotate via config action; new profile/hasJoined responses are signed with the current key");
}

/// Server name reported in authlib-injector metadata by default.
pub const DEFAULT_YGGDRASIL_SERVER_NAME: &str = "AsterYggdrasil";
/// Implementation name reported in authlib-injector metadata by default.
pub const DEFAULT_YGGDRASIL_IMPLEMENTATION_NAME: &str = "AsterYggdrasil";
/// Canonical API root appended to public base URLs when building
/// authlib-injector metadata links.
pub const DEFAULT_YGGDRASIL_API_ROOT: &str = "/api/yggdrasil";
/// Trailing-slash variant advertised in the `X-Authlib-Injector-API-Location`
/// header, matching how launchers commonly spell the location hint.
pub const DEFAULT_YGGDRASIL_API_ROOT_ALI: &str = "/api/yggdrasil/";
/// Launcher access token lifetime, in days, by default: short enough to bound token reuse
/// while sparing users frequent re-login.
pub const DEFAULT_YGGDRASIL_TOKEN_TTL_DAYS: u64 = 15;
/// Active launcher tokens kept per user by default; older tokens are pruned past this cap.
pub const DEFAULT_YGGDRASIL_MAX_ACTIVE_TOKENS: u64 = 10;

/// Effective Minecraft profile name validation rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileNamePolicy {
    /// Canonical Minecraft rule: 3-16 ASCII letters, numbers, or underscores.
    Minecraft,
    /// Relaxed host rule: 3-16 Unicode letters, numbers, or underscores.
    Unicode,
}

impl ProfileNamePolicy {
    /// Every rule in canonical order, used for validation and schema docs.
    pub const ALL: [Self; 2] = [Self::Minecraft, Self::Unicode];

    /// Stable config value and schema option name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Minecraft => "minecraft",
            Self::Unicode => "unicode",
        }
    }

    fn from_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "minecraft" | "ascii" => Some(Self::Minecraft),
            "unicode" => Some(Self::Unicode),
            _ => None,
        }
    }

    /// Whether `name` is valid under this rule.
    pub fn is_valid(self, name: &str) -> bool {
        aster_yggdrasil_protocol::profile_name_is_valid(name, self.allows_non_ascii())
    }

    /// Whether this rule accepts non-ASCII letters and numbers.
    pub const fn allows_non_ascii(self) -> bool {
        matches!(self, Self::Unicode)
    }

    /// Client-facing validation message for this rule.
    pub const fn invalid_message(self) -> &'static str {
        match self {
            Self::Minecraft => aster_yggdrasil_protocol::MINECRAFT_PROFILE_NAME_INVALID_MESSAGE,
            Self::Unicode => aster_yggdrasil_protocol::PROFILE_NAME_INVALID_MESSAGE,
        }
    }

    /// Whether authlib-injector must enforce its username character check:
    /// enabled exactly when the effective rule rejects non-ASCII characters.
    pub const fn requires_username_check(self) -> bool {
        !self.allows_non_ascii()
    }
}

impl FromStr for ProfileNamePolicy {
    type Err = ConfigValueProblem;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_single_string_enum_selection(value, "minecraft or unicode", Self::from_name)
    }
}

impl fmt::Display for ProfileNamePolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl SettingValue for ProfileNamePolicy {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringEnum;
}

/// A launcher session's lifetime in days: 1 day to 365 days, the longest session Forge issues.
#[derive(Debug)]
pub enum LauncherTokenDaysBounds {}

impl Bounds for LauncherTokenDaysBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 365;
    const NAME: &'static str = "launcher session lifetime (days)";
}

impl CountBounds for LauncherTokenDaysBounds {}

/// A value of [`LauncherTokenDaysBounds`].
pub type LauncherTokenDays = Bounded<LauncherTokenDaysBounds>;

/// Seconds in a day, for [`launcher_token_lifetime`].
const SECS_PER_DAY: u64 = 86_400;

/// The bearer session lifetime of `days`. 365 days is Forge's longest session, so every value of
/// the setting fits.
///
/// # Errors
///
/// The [`SettingError`] of a lifetime outside Forge's session bounds, which the setting's own
/// bounds rule out.
pub fn launcher_token_lifetime(days: LauncherTokenDays) -> Result<TokenLifetime, SettingError> {
    TokenLifetime::try_from(days.get::<u64>().saturating_mul(SECS_PER_DAY))
}
/// Largest uploaded texture file by default, in bytes (4 MiB; a 64x64 skin PNG is far below).
pub const DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES: u64 = 4 * 1024 * 1024;
/// Largest texture pixel count (width times height) by default (4096x4096), checked from the
/// PNG dimensions before a full decode.
pub const DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS: u64 = 4096 * 4096;
/// Built-in texture domain whitelist entries, always advertised in authlib-injector metadata.
pub const DEFAULT_YGGDRASIL_SKIN_DOMAINS: &[&str] = &[".minecraft.net", ".mojang.com"];

/// Snapshot of the runtime Yggdrasil/authlib-injector policy: protocol
/// metadata flags, token budgets, texture upload limits, and signature keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeYggdrasilPolicy {
    /// Server name exposed in authlib-injector metadata.
    pub server_name: String,
    /// Implementation name exposed in authlib-injector metadata.
    pub implementation_name: String,
    /// Whether launcher login by profile name is allowed.
    pub allow_profile_name_login: bool,
    /// Profile name validation rule used by every profile endpoint and
    /// authlib-injector metadata.
    pub profile_name_policy: ProfileNamePolicy,
    /// Whether skin uploads are accepted.
    pub allow_skin_upload: bool,
    /// Whether cape uploads are accepted.
    pub allow_cape_upload: bool,
    /// Whether profile key (player certificate) endpoints are enabled.
    pub enable_profile_key: bool,
    /// Whether Mojang anti-feature policy endpoints are exposed.
    pub enable_mojang_anti_features: bool,
    /// Launcher session lifetime, in days.
    pub token_ttl_days: LauncherTokenDays,
    /// Live launcher sessions kept per account; issuing one beyond it revokes the oldest.
    pub max_active_tokens: BearerSessions,
    /// Maximum uploaded texture file size in bytes.
    pub max_texture_upload_bytes: u64,
    /// Maximum texture pixel count (width times height).
    pub max_texture_pixels: u64,
    /// Texture domain whitelist entries advertised in metadata: the built-in entries, the
    /// configured ones and the hosts of the base URLs. A leading dot matches any subdomain,
    /// otherwise the entry matches the host exactly.
    pub skin_domains: Vec<String>,
    /// Authlib-injector API root URLs; the public site origins joined with
    /// [`DEFAULT_YGGDRASIL_API_ROOT`] when none is configured.
    pub public_base_urls: Vec<String>,
    /// Base URL prepended to public URLs for uploaded (stored) textures;
    /// `None` means uploaded textures fall back to the API-root origin.
    pub texture_public_base_url: Option<String>,
    /// RSA public key (PEM) advertised in metadata for verifying signed
    /// textures; startup and the rotate action keep it matching the private key.
    pub signature_public_key: String,
    /// RSA private key (PEM, PKCS#8 or PKCS#1) used to sign textures, sealed; not set
    /// when texture signing is not configured.
    pub signature_private_key: SealedSecret,
}

impl RuntimeYggdrasilPolicy {
    /// The policy the stored settings give, with the public base URLs derived from the site
    /// origins when none is configured.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        let PublicBaseUrls(mut public_base_urls) = YGGDRASIL_PUBLIC_BASE_URL.read(values)?;
        if public_base_urls.is_empty() {
            public_base_urls = dedup(
                PUBLIC_SITE_URL
                    .read(values)?
                    .as_slice()
                    .iter()
                    .map(|origin| {
                        site_url::join_origin_and_path(origin, DEFAULT_YGGDRASIL_API_ROOT)
                    }),
            );
        }
        let TexturePublicBaseUrl(texture_public_base_url) =
            YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.read(values)?;
        let SkinDomains(configured_domains) = YGGDRASIL_SKIN_DOMAINS.read(values)?;
        let skin_domains = dedup(
            DEFAULT_YGGDRASIL_SKIN_DOMAINS
                .iter()
                .map(|domain| (*domain).to_owned())
                .chain(configured_domains)
                .chain(
                    public_base_urls
                        .iter()
                        .chain(&texture_public_base_url)
                        .filter_map(|base_url| Url::parse(base_url).ok())
                        .filter_map(|url| url.host_str().map(str::to_ascii_lowercase)),
                ),
        );
        Ok(Self {
            server_name: YGGDRASIL_SERVER_NAME.read(values)?,
            implementation_name: YGGDRASIL_IMPLEMENTATION_NAME.read(values)?,
            allow_profile_name_login: YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN.read(values)?.get(),
            profile_name_policy: YGGDRASIL_PROFILE_NAME_POLICY.read(values)?,
            allow_skin_upload: YGGDRASIL_ALLOW_SKIN_UPLOAD.read(values)?.get(),
            allow_cape_upload: YGGDRASIL_ALLOW_CAPE_UPLOAD.read(values)?.get(),
            enable_profile_key: YGGDRASIL_ENABLE_PROFILE_KEY.read(values)?.get(),
            enable_mojang_anti_features: YGGDRASIL_ENABLE_MOJANG_ANTI_FEATURES.read(values)?.get(),
            token_ttl_days: YGGDRASIL_TOKEN_TTL_DAYS.read(values)?,
            max_active_tokens: YGGDRASIL_MAX_ACTIVE_TOKENS.read(values)?,
            max_texture_upload_bytes: YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES.read(values)?.into(),
            max_texture_pixels: YGGDRASIL_MAX_TEXTURE_PIXELS.read(values)?.into(),
            skin_domains,
            public_base_urls,
            texture_public_base_url,
            signature_public_key: YGGDRASIL_SIGNATURE_PUBLIC_KEY.read(values)?.0,
            signature_private_key: YGGDRASIL_SIGNATURE_PRIVATE_KEY.read(values)?,
        })
    }

    /// Builds the comma-separated Yggdrasil `uploadableTextures` property value
    /// ("skin", "cape", or both) from the current upload switches.
    pub fn uploadable_textures_value(&self) -> String {
        let mut values = Vec::new();
        if self.allow_skin_upload {
            values.push("skin");
        }
        if self.allow_cape_upload {
            values.push("cape");
        }
        values.join(",")
    }
}

/// `items` in order, without repeats.
fn dedup(items: impl IntoIterator<Item = String>) -> Vec<String> {
    items.into_iter().fold(Vec::new(), |mut unique, item| {
        if !unique.contains(&item) {
            unique.push(item);
        }
        unique
    })
}

/// The entries of a stored JSON array of strings, refused as `setting`.
fn string_list(setting: &'static str, value: &str) -> Result<Vec<String>, SettingValueError> {
    value
        .parse::<StringList>()
        .map(|list| list.0)
        .map_err(|problem| SettingValueError::new(setting, SettingValueProblem::Shape(problem)))
}

/// Writes `items` as a JSON array of strings.
fn write_string_list(formatter: &mut fmt::Formatter<'_>, items: &[String]) -> fmt::Result {
    let json = serde_json::to_string(items).map_err(|_| fmt::Error)?;
    formatter.write_str(&json)
}

/// The configured texture domain whitelist entries: a JSON array of host rules
/// (`example.com` for the host itself, `.example.com` for its subdomains), lower-cased, in
/// order, without repeats. The built-in entries are always advertised besides these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinDomains(Vec<String>);

impl SkinDomains {
    /// The built-in entries, the stored default.
    #[must_use]
    pub fn built_in() -> Self {
        Self(
            DEFAULT_YGGDRASIL_SKIN_DOMAINS
                .iter()
                .map(|domain| (*domain).to_owned())
                .collect(),
        )
    }
}

impl FromStr for SkinDomains {
    type Err = SettingValueError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        const SETTING: &str = "yggdrasil_skin_domains";
        let domains = string_list(SETTING, value)?
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let domain = entry.trim().to_ascii_lowercase();
                let problem = if domain.is_empty() {
                    Some(SettingValueProblem::EmptyEntry { index })
                } else if is_host_rule(&domain) {
                    None
                } else {
                    Some(SettingValueProblem::InvalidHostRule { index })
                };
                problem.map_or(Ok(domain), |problem| {
                    Err(SettingValueError::new(SETTING, problem))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self(dedup(domains)))
    }
}

impl fmt::Display for SkinDomains {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_string_list(formatter, &self.0)
    }
}

impl SettingValue for SkinDomains {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringArray;
}

/// Whether `domain` (lower-cased, trimmed) is a host rule: hostname labels, optionally after a
/// leading dot; no scheme, path, port, wildcard or whitespace.
fn is_host_rule(domain: &str) -> bool {
    let host = domain.strip_prefix('.').unwrap_or(domain);
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
}

/// The configured authlib-injector API root URLs: a JSON array of http(s) base URLs without
/// query or fragment, normalized, in order, without repeats. Empty means the site origins
/// joined with [`DEFAULT_YGGDRASIL_API_ROOT`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicBaseUrls(Vec<String>);

impl FromStr for PublicBaseUrls {
    type Err = SettingValueError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        const SETTING: &str = "yggdrasil_public_base_url";
        let urls = string_list(SETTING, value)?
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                aster_forge_utils::url::normalize_http_base_url(
                    &entry,
                    "yggdrasil public base URL",
                    HttpBaseUrlOptions::required_without_query_fragment(),
                )
                .ok()
                .flatten()
                .ok_or(SettingValueError::new(
                    SETTING,
                    SettingValueProblem::InvalidBaseUrlEntry { index },
                ))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self(dedup(urls)))
    }
}

impl fmt::Display for PublicBaseUrls {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_string_list(formatter, &self.0)
    }
}

impl SettingValue for PublicBaseUrls {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringArray;
}

/// The base URL of uploaded textures: an http(s) URL without query or fragment, or empty for
/// none (uploaded textures are then served from the API root's origin).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TexturePublicBaseUrl(Option<String>);

impl FromStr for TexturePublicBaseUrl {
    type Err = SettingValueError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        aster_forge_utils::url::normalize_http_base_url(
            value,
            "yggdrasil texture public base URL",
            HttpBaseUrlOptions::optional_without_query_fragment(),
        )
        .map(Self)
        .map_err(|_| {
            SettingValueError::new(
                "yggdrasil_texture_public_base_url",
                SettingValueProblem::InvalidBaseUrl,
            )
        })
    }
}

impl fmt::Display for TexturePublicBaseUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0.as_deref().unwrap_or_default())
    }
}

impl SettingValue for TexturePublicBaseUrl {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::String;
}

/// The texture signature verification key: an RSA public key in PEM (SPKI or PKCS#1),
/// trimmed, or empty while no signing key is configured.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignaturePublicKeyPem(String);

impl FromStr for SignaturePublicKeyPem {
    type Err = SettingValueError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let pem = value.trim();
        if !pem.is_empty()
            && PublicKey::from_public_key_pem(pem).is_err()
            && PublicKey::from_pkcs1_pem(pem).is_err()
        {
            return Err(SettingValueError::new(
                "yggdrasil_signature_public_key",
                SettingValueProblem::NotRsaPublicKey,
            ));
        }
        Ok(Self(pem.to_owned()))
    }
}

impl fmt::Display for SignaturePublicKeyPem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl SettingValue for SignaturePublicKeyPem {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::Multiline;
}

/// States the direct-link tradeoff while `yggdrasil_texture_public_base_url` is configured:
/// texture URLs then leave the server's control, so withdrawal, visibility and moderation
/// decisions stop applying to the bucket's content. A warning, not a refusal — bandwidth
/// offload is a legitimate operator choice (#245), and the tradeoff is the operator's to make.
pub fn log_direct_texture_links(values: &dyn ConfigValueLookup<Product>) {
    let TexturePublicBaseUrl(base_url) = match YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.read(values) {
        Ok(base_url) => base_url,
        // The refusal of a stored value is startup's business (`load_at_startup`'s write-as-read
        // check); this warning must not shadow it.
        Err(error) => {
            tracing::debug!(
                %error,
                "not warning about direct texture links: the setting did not read"
            );
            return;
        }
    };
    if base_url.is_some() {
        tracing::warn!(
            setting = YGGDRASIL_TEXTURE_PUBLIC_BASE_URL.key(),
            "direct texture object links are configured: uploaded texture URLs bypass the \
             server, so withdrawal, visibility and moderation decisions do not apply to \
             content served from the bucket; deployments that need origin-level revocation \
             must not configure this setting"
        );
    }
}

#[cfg(test)]
mod tests;
