//! Static configuration schema.
//!
//! Values in this module are loaded from the deployment configuration at
//! process startup. They are intentionally separate from `RuntimeConfig`, which
//! stores settings that can be edited through the admin API while the service
//! is running.

use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};

use aster_forge_cache::CacheConfig;
use aster_forge_config::{ConfigCoreError, ConfigSyncConfig, ValidatableConfig};
use aster_forge_logging::LoggingConfig;
use aster_forge_metrics::ObservabilityConfig;
use aster_forge_utils::numbers::{non_zero_u32, non_zero_u64};
use aster_yggdrasil_texture_storage::TextureStorageConfig;
use secrecy::SecretString;

/// Fixed CSRF cookie name shared across Aster products (Drive uses the same
/// name); cookies are host-only, so same-named cookies cannot collide across
/// deployment hosts.
pub const DEFAULT_AUTH_CSRF_COOKIE_NAME: &str = "aster_csrf";
/// Fixed CSRF request header name aligned with AsterDrive and common backend
/// framework conventions.
pub const DEFAULT_AUTH_CSRF_HEADER_NAME: &str = "X-CSRF-Token";

/// Default per-process limit for concurrent Argon2 password hash/verify jobs,
/// sourced from `aster_forge_auth` so Aster product defaults stay coherent.
pub const DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY: usize =
    aster_forge_auth::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY;

/// Root of the static TOML configuration file. Every section defaults so a
/// minimal file boots; only startup-time settings live here, while
/// runtime-editable settings are served from the `system_config` table.
#[derive(Debug, Deserialize, Serialize, Clone, Default, aster_forge_config::ValidateConfig)]
#[validate_config(cross_section = Config::cross_section)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Deployment topology and its shared-dependency requirements.
    #[serde(default)]
    pub deployment: crate::config::deployment::DeploymentConfig,
    /// HTTP bind address, worker count, and temp directory.
    #[serde(default)]
    pub server: ServerConfig,
    /// Graceful shutdown budgets for background workers.
    #[serde(default)]
    pub worker: crate::config::worker::WorkerConfig,
    /// Database URL, pool size, and connect retry count: Forge's `[database]` section. The
    /// loader fills the default SQLite URL and anchors relative SQLite paths to the instance
    /// root; [`Config::database_config`] resolves it.
    #[serde(default)]
    pub database: aster_forge_db::DatabaseConfigInput,
    /// JWT secrets, CSRF names, and password-hash concurrency.
    #[serde(default)]
    pub auth: AuthConfig,
    /// Cache backend selection and connection settings.
    #[serde(default)]
    pub cache: CacheConfig,
    /// Pub/sub backend used to propagate runtime config reloads between
    /// instances. The channel derives from [`crate::components::PRODUCT_NAMESPACE`] and the
    /// endpoint's Redis database; a `topic` key is refused.
    #[serde(default)]
    pub config_sync: ConfigSyncConfig,
    /// Where texture files are stored (local disk or S3/MinIO).
    /// TOML/wire key remains `object_storage` for deployed configuration files.
    #[serde(default, rename = "object_storage", alias = "texture_storage")]
    pub texture_storage: TextureStorageConfig,
    /// Log format, level, and output wiring.
    #[serde(default)]
    pub logging: LoggingConfig,
    /// Metrics/observability exporter settings; loading tolerates a missing
    /// or partially specified section.
    #[serde(
        default,
        deserialize_with = "crate::config::metrics::deserialize_observability"
    )]
    pub observability: ObservabilityConfig,
    /// Trusted proxy ranges used to recover real client IPs.
    #[serde(default)]
    pub network_trust: NetworkTrustConfig,
    /// Per-tier rate limit thresholds and global switch.
    #[serde(default)]
    pub rate_limit: RateLimitConfig,
    /// Where the app (`/app/**`) and the landing page are served from.
    #[serde(default)]
    pub frontend: crate::config::frontend::FrontendConfig,
}

impl Config {
    /// Cross-section rules, run by the derived `validate()` after every section's own rules.
    fn cross_section(&self) -> aster_forge_config::Result<()> {
        let issues = crate::config::deployment::static_issues(self);
        if issues.is_empty() {
            return Ok(());
        }
        Err(ConfigCoreError::invalid_section(
            "deployment",
            crate::errors::AsterError::config_error(format!(
                "invalid deployment profile '{}': {}",
                self.deployment.profile.as_str(),
                issues.join("; ")
            )),
        ))
    }

    /// The validated database configuration to connect with: the `[database]` URL, or the
    /// default SQLite database. A loaded configuration already holds the default URL anchored
    /// under the instance root; a `Config` built in memory resolves the default relative to
    /// the working directory.
    ///
    /// # Errors
    ///
    /// A configuration error when the section is refused (an empty URL, credentials that do
    /// not combine with the URL, `pool_size = 0`, a backend this build does not compile).
    pub fn database_config(&self) -> crate::errors::Result<aster_forge_db::DatabaseConfig> {
        self.database
            .clone()
            .resolve(crate::utils::paths::DEFAULT_CONFIG_SQLITE_DATABASE_URL)
            .map_err(crate::errors::AsterError::from)
    }
}

/// `[server]` section: HTTP listener and per-process scratch settings.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ServerConfig {
    /// Bind address; defaults to `127.0.0.1` so a fresh install is not
    /// exposed on all interfaces.
    #[serde(default = "ServerConfig::default_host")]
    pub host: String,
    /// Bind port; defaults to 3000.
    #[serde(default = "ServerConfig::default_port")]
    pub port: u16,
    /// `0` means use the number of CPUs.
    #[serde(default)]
    pub workers: usize,
    /// Scratch directory for uploads and other transient files; relative
    /// values resolve against the instance root at load time. Defaults to
    /// `<data>/.tmp`.
    #[serde(default = "ServerConfig::default_temp_dir")]
    pub temp_dir: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: Self::default_host(),
            port: Self::default_port(),
            workers: 0,
            temp_dir: Self::default_temp_dir(),
        }
    }
}

impl ServerConfig {
    fn default_host() -> String {
        "127.0.0.1".to_string()
    }
    fn default_port() -> u16 {
        3000
    }
    fn default_temp_dir() -> String {
        crate::utils::paths::DEFAULT_CONFIG_TEMP_DIR.to_string()
    }
}

impl ValidatableConfig for ServerConfig {
    fn validate(&self) -> aster_forge_config::Result<()> {
        Ok(())
    }
}

/// `[auth]` section: secrets and auth-related naming set only at startup.
#[derive(Debug, Deserialize, Clone)]
pub struct AuthConfig {
    /// HMAC secret for signing and verifying JWTs. Generated on first startup
    /// and persisted into the config file; rotating it invalidates every
    /// outstanding token.
    #[serde(default = "AuthConfig::default_jwt_secret")]
    pub jwt_secret: secrecy::SecretString,
    /// Symmetric secret for MFA-related key derivation. Generated on first
    /// startup and persisted into the config file.
    #[serde(default = "AuthConfig::default_mfa_secret_key")]
    pub mfa_secret_key: secrecy::SecretString,
    /// Master key sealing the Yggdrasil signature private key stored in
    /// `system_config`. Generated on first startup and persisted into the
    /// config file (or supplied through
    /// `ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY`). Must be a valid Forge master
    /// key; server startup refuses anything else. Losing or replacing it makes the
    /// stored signature key unreadable: back it up together with the database.
    #[serde(default = "AuthConfig::unset_secret")]
    pub signature_key_secret_key: secrecy::SecretString,
    /// Master key of the one-time verification tokens and send cooldowns
    /// (activation, password reset and email change): Forge derives the
    /// verification code hash key and the cooldown digest key from it.
    /// Generated on first startup and persisted into the config file (or
    /// supplied through `ASTER__AUTH__VERIFICATION_SECRET_KEY`); server startup
    /// refuses a missing or weak one. Replacing it ends running send cooldowns
    /// early; links already mailed stay valid.
    #[serde(default = "AuthConfig::unset_secret")]
    pub verification_secret_key: secrecy::SecretString,
    /// Per-process cap for concurrent Argon2 password hash/verify jobs.
    ///
    /// Each job reserves about 64 MiB of Argon2 working memory. Changing this
    /// value requires a restart.
    #[serde(default = "AuthConfig::default_password_hash_max_concurrency")]
    pub password_hash_max_concurrency: usize,
    /// Whether the first system_config seed should set auth_cookie_secure to false.
    #[serde(default = "AuthConfig::default_bootstrap_insecure_cookies")]
    pub bootstrap_insecure_cookies: bool,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            jwt_secret: Self::default_jwt_secret(),
            mfa_secret_key: Self::default_mfa_secret_key(),
            signature_key_secret_key: Self::generated_master_key(),
            verification_secret_key: Self::generated_master_key(),
            password_hash_max_concurrency: Self::default_password_hash_max_concurrency(),
            bootstrap_insecure_cookies: Self::default_bootstrap_insecure_cookies(),
        }
    }
}

// Manual impl: the default `config.toml` writer needs the real values (a
// generated secret must land in the file), while `Debug` stays redacted via
// `SecretString`.
impl serde::Serialize for AuthConfig {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use secrecy::ExposeSecret as _;
        use serde::ser::SerializeStruct as _;
        let mut state = serializer.serialize_struct("AuthConfig", 6)?;
        state.serialize_field("jwt_secret", self.jwt_secret.expose_secret())?;
        state.serialize_field("mfa_secret_key", self.mfa_secret_key.expose_secret())?;
        state.serialize_field(
            "signature_key_secret_key",
            self.signature_key_secret_key.expose_secret(),
        )?;
        state.serialize_field(
            "verification_secret_key",
            self.verification_secret_key.expose_secret(),
        )?;
        state.serialize_field(
            "password_hash_max_concurrency",
            &self.password_hash_max_concurrency,
        )?;
        state.serialize_field(
            "bootstrap_insecure_cookies",
            &self.bootstrap_insecure_cookies,
        )?;
        state.end()
    }
}

impl AuthConfig {
    fn random_hex_secret() -> SecretString {
        use rand::RngExt;
        let mut rng = rand::rng();
        let bytes: [u8; 32] = rng.random();
        let hex: String = bytes.iter().map(|b| format!("{:02x}", b)).collect();
        SecretString::from(hex)
    }
    fn default_jwt_secret() -> SecretString {
        Self::random_hex_secret()
    }
    fn default_mfa_secret_key() -> SecretString {
        Self::random_hex_secret()
    }
    /// A fresh Forge master key (32 random bytes as hex), the form the
    /// loader writes back for a missing key.
    pub(crate) fn generated_master_key() -> SecretString {
        SecretString::from(
            aster_forge_crypto::MasterKey::generate()
                .expose_secret()
                .to_owned(),
        )
    }
    /// A key absent from both the file and the environment: empty, which the
    /// master-key check refuses, so it can never seal anything.
    fn unset_secret() -> SecretString {
        SecretString::from(String::new())
    }
    /// The validated master key sealing the Yggdrasil signature private key.
    ///
    /// # Errors
    /// A configuration error naming the setting and the fix when the key is
    /// unset or fails the Forge master-key rule; it never contains the key.
    pub fn signature_key_master_key(&self) -> crate::errors::Result<aster_forge_crypto::MasterKey> {
        master_key(
            "auth.signature_key_secret_key",
            "ASTER__AUTH__SIGNATURE_KEY_SECRET_KEY",
            &self.signature_key_secret_key,
        )
    }
    /// The validated master key of the verification tokens and cooldowns.
    ///
    /// # Errors
    /// A configuration error naming the setting and the fix when the key is
    /// unset or fails the Forge master-key rule; it never contains the key.
    pub fn verification_master_key(&self) -> crate::errors::Result<aster_forge_crypto::MasterKey> {
        master_key(
            "auth.verification_secret_key",
            "ASTER__AUTH__VERIFICATION_SECRET_KEY",
            &self.verification_secret_key,
        )
    }
    fn default_password_hash_max_concurrency() -> usize {
        DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY
    }
    fn default_bootstrap_insecure_cookies() -> bool {
        false
    }
}

/// Validates a configured master key with the Forge rule. `name` is the
/// setting and `env_var` its environment override, both quoted in the error;
/// the key itself never is.
fn master_key(
    name: &str,
    env_var: &str,
    value: &SecretString,
) -> crate::errors::Result<aster_forge_crypto::MasterKey> {
    use secrecy::ExposeSecret as _;
    let value = value.expose_secret();
    if value.is_empty() {
        return Err(crate::errors::AsterError::config_error(format!(
            "{name} is not set: it is generated into config.toml on the first start; \
             when {env_var} supplies it, set it to at least 32 printable ASCII characters, \
             such as 64 hex characters from 32 random bytes"
        )));
    }
    aster_forge_crypto::MasterKey::new(value)
        .map_err(|problem| crate::errors::AsterError::config_error(format!("{name}: {problem}")))
}

impl ValidatableConfig for AuthConfig {
    fn validate(&self) -> aster_forge_config::Result<()> {
        if self.password_hash_max_concurrency == 0 {
            return Err(ConfigCoreError::invalid_section(
                "auth",
                crate::errors::AsterError::config_error(
                    "auth.password_hash_max_concurrency must be positive",
                ),
            ));
        }
        // The master keys are checked where startup uses them
        // (`signature_key_master_key`, `verification_master_key`), with the
        // full actionable message: commands that never use them do not need
        // them.
        Ok(())
    }
}

/// Network trust configuration from `config.toml`.
///
/// Trusted proxy information affects real client IP detection for rate limiting,
/// authentication, audit logging, and other request-bound modules.
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct NetworkTrustConfig {
    /// Trusted upstream proxy IP ranges, in CIDR or single-IP form. A malformed entry
    /// refuses to load the configuration.
    #[serde(default)]
    pub trusted_proxies: aster_forge_utils::net::TrustedProxies,
}

impl ValidatableConfig for NetworkTrustConfig {
    fn validate(&self) -> aster_forge_config::Result<()> {
        Ok(())
    }
}

/// Rate limiting configuration.
///
/// Four tiers let request classes use different thresholds:
/// - `auth`: authentication and password verification.
/// - `public`: unauthenticated public endpoints.
/// - `api`: general authenticated reads and writes.
/// - `write`: expensive write or administrative operations.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RateLimitConfig {
    /// Master switch; defaults to true so authentication endpoints are
    /// protected out of the box.
    #[serde(default = "RateLimitConfig::default_enabled")]
    pub enabled: bool,
    /// Per-client-IP tier for the credential and auth-flow endpoints (site
    /// login, registration, password and email flows, passkey login,
    /// external-auth flows, Yggdrasil `authenticate`/`signout`); defaults to
    /// 2 seconds per request with a burst of 5. Yggdrasil `refresh`,
    /// `validate` and `invalidate` are exempt, so launcher token traffic never
    /// reaches it. Also the per-username Yggdrasil bucket's thresholds.
    #[serde(
        default = "RateLimitConfig::default_auth",
        deserialize_with = "RateLimitConfig::deserialize_auth"
    )]
    pub auth: RateLimitTier,
    /// Tier for unauthenticated public endpoints; defaults to 1 second per
    /// request with a burst of 30.
    #[serde(
        default = "RateLimitConfig::default_public",
        deserialize_with = "RateLimitConfig::deserialize_public"
    )]
    pub public: RateLimitTier,
    /// Tier for general authenticated reads and writes; defaults to 1 second
    /// per request with a burst of 120.
    #[serde(
        default = "RateLimitConfig::default_api",
        deserialize_with = "RateLimitConfig::deserialize_api"
    )]
    pub api: RateLimitTier,
    /// Tier for expensive write or administrative operations; defaults to 2
    /// seconds per request with a burst of 10.
    #[serde(
        default = "RateLimitConfig::default_write",
        deserialize_with = "RateLimitConfig::deserialize_write"
    )]
    pub write: RateLimitTier,
    /// What a Redis cache that may evict keys means for the deployment-wide limits:
    /// `require_no_eviction` (the default) refuses to start unless Redis never evicts,
    /// `accept_eviction_risk` starts with a warning. Ignored with the memory cache.
    #[serde(default)]
    pub redis_eviction: aster_forge_cache::RedisEvictionPolicy,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            enabled: Self::default_enabled(),
            auth: Self::default_auth(),
            public: Self::default_public(),
            api: Self::default_api(),
            write: Self::default_write(),
            redis_eviction: aster_forge_cache::RedisEvictionPolicy::default(),
        }
    }
}

impl RateLimitConfig {
    fn default_enabled() -> bool {
        true
    }
    fn default_auth() -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: non_zero_u64(2),
            burst_size: non_zero_u32(5),
        }
    }
    fn default_public() -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: non_zero_u64(1),
            burst_size: non_zero_u32(30),
        }
    }
    fn default_api() -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: non_zero_u64(1),
            burst_size: non_zero_u32(120),
        }
    }
    fn default_write() -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: non_zero_u64(2),
            burst_size: non_zero_u32(10),
        }
    }

    // A tier section that sets only one field takes the other from that
    // tier's own default, so `[rate_limit.auth]` with just
    // `seconds_per_request` keeps the auth burst of 5 instead of a generic
    // field default.
    fn deserialize_auth<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RateLimitTier, D::Error> {
        PartialRateLimitTier::deserialize(d).map(|tier| tier.or(Self::default_auth()))
    }
    fn deserialize_public<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<RateLimitTier, D::Error> {
        PartialRateLimitTier::deserialize(d).map(|tier| tier.or(Self::default_public()))
    }
    fn deserialize_api<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RateLimitTier, D::Error> {
        PartialRateLimitTier::deserialize(d).map(|tier| tier.or(Self::default_api()))
    }
    fn deserialize_write<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<RateLimitTier, D::Error> {
        PartialRateLimitTier::deserialize(d).map(|tier| tier.or(Self::default_write()))
    }
}

/// A tier section as written in the config file; omitted fields fall back to
/// the enclosing tier's default (see [`RateLimitConfig`]).
#[derive(Deserialize)]
struct PartialRateLimitTier {
    seconds_per_request: Option<NonZeroU64>,
    burst_size: Option<NonZeroU32>,
}

impl PartialRateLimitTier {
    fn or(self, defaults: RateLimitTier) -> RateLimitTier {
        RateLimitTier {
            seconds_per_request: self
                .seconds_per_request
                .unwrap_or(defaults.seconds_per_request),
            burst_size: self.burst_size.unwrap_or(defaults.burst_size),
        }
    }
}

impl ValidatableConfig for RateLimitConfig {
    /// Tier bounds are enforced by the `NonZero` field types; each tier's span
    /// (`burst_size × seconds_per_request`) must fit the shared GCRA limit.
    fn validate(&self) -> aster_forge_config::Result<()> {
        for (name, tier) in [
            ("auth", &self.auth),
            ("public", &self.public),
            ("api", &self.api),
            ("write", &self.write),
        ] {
            tier.gcra_limit().map_err(|error| {
                ConfigCoreError::invalid_section(
                    "rate_limit",
                    crate::errors::AsterError::config_error(format!("rate_limit.{name}: {error}")),
                )
            })?;
        }
        Ok(())
    }
}

impl RateLimitTier {
    /// The tier as Forge's GCRA limit.
    ///
    /// # Errors
    /// [`aster_forge_cache::GcraLimitError`] when `burst_size × seconds_per_request` exceeds
    /// the longest span the shared limiter accepts.
    pub fn gcra_limit(
        &self,
    ) -> std::result::Result<aster_forge_cache::GcraLimitConfig, aster_forge_cache::GcraLimitError>
    {
        aster_forge_cache::GcraLimitConfig::new(self.seconds_per_request, self.burst_size)
    }
}

/// One rate limit tier: a refill interval plus a bucket depth.
///
/// Fields omitted in the config file take the enclosing tier's default, not a
/// generic one; [`RateLimitConfig`] resolves them per tier.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RateLimitTier {
    /// Sustained rate: at least this many seconds must pass between requests
    /// for the bucket to fully refill. Must be non-zero.
    pub seconds_per_request: NonZeroU64,
    /// Allowed short-term burst on top of the sustained rate, in requests.
    /// Must be non-zero.
    pub burst_size: NonZeroU32,
}

#[cfg(test)]
mod tests {
    use super::{Config, RateLimitConfig};

    #[test]
    fn rate_limit_defaults_to_enabled() {
        assert!(RateLimitConfig::default().enabled);
        assert!(Config::default().rate_limit.enabled);
    }

    #[test]
    fn auth_config_uses_forge_password_hash_concurrency_default() {
        let config = Config::default();
        assert_eq!(
            config.auth.password_hash_max_concurrency,
            aster_forge_auth::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY
        );
    }

    /// A zero Argon2 budget is a startup-blocking section failure: the loader
    /// pipeline must refuse to hand back the configuration.
    #[test]
    fn auth_section_rejects_zero_password_hash_concurrency() {
        let config: Config = toml::from_str("[auth]\npassword_hash_max_concurrency = 0\n").unwrap();
        let error = aster_forge_config::load_config(|| Ok::<_, std::convert::Infallible>(config))
            .unwrap_err();
        assert!(
            error
                .operator_detail()
                .to_string()
                .contains("password_hash_max_concurrency must be positive"),
            "{}",
            error.operator_detail()
        );
    }
}
