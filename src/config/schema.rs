//! Static configuration schema.
//!
//! Values in this module are loaded from the deployment configuration at
//! process startup. They are intentionally separate from `RuntimeConfig`, which
//! stores settings that can be edited through the admin API while the service
//! is running.

use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};

use aster_forge_auth::credentials::PasswordHashConcurrency;
use aster_forge_cache::{CacheConfig, GcraLimitConfig, RedisEvictionPolicy};
use aster_forge_config::system::ConfigSyncConfig;
use aster_forge_config::{ConfigCoreError, ValidatableConfig};
use aster_forge_logging::LoggingConfig;
use aster_forge_metrics::ObservabilityConfig;
use aster_forge_utils::net::TrustedProxies;
use aster_yggdrasil_texture_storage::TextureStorageConfig;
use secrecy::SecretString;

/// Default per-process limit for concurrent Argon2 password hash/verify jobs,
/// sourced from `aster_forge_auth` so Aster product defaults stay coherent.
pub const DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY: PasswordHashConcurrency =
    aster_forge_auth::credentials::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY;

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
    /// Database URL, pool size, and connect retry count. A missing URL is the
    /// instance's SQLite file ([`Config::database_config`]).
    #[serde(default)]
    pub database: aster_forge_db::DatabaseConfigInput,
    /// JWT secrets, CSRF names, and password-hash concurrency.
    #[serde(default)]
    pub auth: AuthConfig,
    /// Cache backend selection and connection settings.
    #[serde(default)]
    pub cache: CacheConfig,
    /// Pub/sub backend used to propagate runtime config reloads between
    /// instances; the channel is derived from the product namespace.
    #[serde(default)]
    pub config_sync: ConfigSyncConfig,
    /// Where texture files are stored (local disk or S3/MinIO).
    /// TOML/wire key remains `object_storage` for deployed configuration files.
    #[serde(default, rename = "object_storage")]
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
    /// The master key product secrets are sealed with at rest.
    #[serde(default)]
    pub secrets: crate::config::secrets::SecretsConfig,
}

impl Config {
    /// The database configuration to connect with: `[database]`, with the
    /// instance's SQLite file when it names no URL, validated by Forge.
    ///
    /// # Errors
    /// Returns the [`aster_forge_db::DbConfigProblem`] Forge refuses the
    /// section with.
    pub fn database_config(
        &self,
    ) -> std::result::Result<aster_forge_db::DatabaseConfig, aster_forge_db::DbConfigProblem> {
        self.database
            .clone()
            .resolve(crate::utils::paths::DEFAULT_CONFIG_SQLITE_DATABASE_URL)
    }

    /// Cross-section rules only: section invariants run through the generated
    /// `ValidateConfig` pass before this.
    fn cross_section(&self) -> aster_forge_config::Result<()> {
        let issues = crate::config::deployment::static_issues(self);
        if issues.is_empty() {
            return Ok(());
        }
        Err(ConfigCoreError::invalid_section(
            "deployment",
            crate::config::deployment::DeploymentIssues {
                profile: self.deployment.profile.as_str(),
                issues,
            },
        ))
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
    /// Per-process cap for concurrent Argon2 password hash/verify jobs.
    ///
    /// Each job reserves about 64 MiB of Argon2 working memory. Changing this
    /// value requires a restart.
    #[serde(default = "AuthConfig::default_password_hash_max_concurrency")]
    pub password_hash_max_concurrency: PasswordHashConcurrency,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            jwt_secret: Self::default_jwt_secret(),
            password_hash_max_concurrency: Self::default_password_hash_max_concurrency(),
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
        let mut state = serializer.serialize_struct("AuthConfig", 2)?;
        state.serialize_field("jwt_secret", self.jwt_secret.expose_secret())?;
        state.serialize_field(
            "password_hash_max_concurrency",
            &self.password_hash_max_concurrency,
        )?;
        state.end()
    }
}

impl AuthConfig {
    /// A fresh secret for `jwt_secret`: 32 random bytes in hex, as the
    /// configuration file stores it on first start.
    pub(crate) fn generate_secret() -> String {
        use rand::RngExt;
        let mut rng = rand::rng();
        let bytes: [u8; 32] = rng.random();
        bytes.iter().map(|b| format!("{:02x}", b)).collect()
    }
    fn default_jwt_secret() -> SecretString {
        SecretString::from(Self::generate_secret())
    }
    fn default_password_hash_max_concurrency() -> PasswordHashConcurrency {
        DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY
    }
}

/// `password_hash_max_concurrency` is checked by its type when it is read.
impl ValidatableConfig for AuthConfig {
    fn validate(&self) -> aster_forge_config::Result<()> {
        Ok(())
    }
}

/// Network trust configuration from `config.toml`.
///
/// Trusted proxy information affects real client IP detection for rate limiting,
/// authentication, audit logging, and other request-bound modules.
///
/// A configuration that omits `trusted_proxies` trusts the `private` preset
/// (RFC 1918, the RFC 6598 shared range and RFC 4193 unique-local addresses):
/// a fresh deployment behind a terminating reverse proxy — a platform's
/// forwarding plane, a Docker bridge or a private LAN proxy — then accepts
/// same-origin requests out of the box, where trusting nobody would refuse the
/// first session POST as untrusted. A deployment on a shared network, VPC or
/// cluster should set `trusted_proxies = []` explicitly (trusting nobody, as
/// before the default changed) or list only its own proxy addresses, so another
/// peer's forwarded headers are not taken at face value.
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct NetworkTrustConfig {
    /// Trusted upstream proxy IP ranges, in CIDR or single-IP form, or the
    /// keyword `private` (the preset above). An empty or invalid entry refuses
    /// the whole configuration at load; an explicit `[]` trusts nobody.
    pub trusted_proxies: TrustedProxies,
}

/// The `private` keyword of Forge's [`TrustedProxies`]: RFC 1918 (`10.0.0.0/8`,
/// `172.16.0.0/12`, `192.168.0.0/16`), the RFC 6598 shared range (`100.64.0.0/10`) and RFC 4193
/// unique-local addresses (`fc00::/7`).
pub const TRUSTED_PROXIES_PRIVATE_KEYWORD: &str = "private";

/// The configuration's default trust: the `private` preset. It always parses.
fn default_trusted_proxies() -> TrustedProxies {
    #[expect(
        clippy::expect_used,
        reason = "the private keyword is one of TrustedProxies::parse's accepted entries by \
                  construction, so the default cannot fail; a failure would be Forge's bug"
    )]
    TrustedProxies::parse(&[TRUSTED_PROXIES_PRIVATE_KEYWORD])
        .expect("the private preset always parses")
}

impl Default for NetworkTrustConfig {
    fn default() -> Self {
        Self {
            trusted_proxies: default_trusted_proxies(),
        }
    }
}

impl ValidatableConfig for NetworkTrustConfig {
    /// Entries are validated by [`TrustedProxies`]'s deserializer.
    fn validate(&self) -> aster_forge_config::Result<()> {
        Ok(())
    }
}

/// Rate limiting configuration.
///
/// Four tiers let request classes use different thresholds:
/// - `auth`: the site's sign-in and auth flows, and the per-username attempt
///   bucket.
/// - `yggdrasil_auth`: the launcher's password endpoints (Yggdrasil
///   `authenticate` and `signout`).
/// - `public`: unauthenticated public endpoints.
/// - `api`: authenticated reads and writes, the admin API included.
///
/// On a Redis cache every tier enforces one limit across all instances; on
/// the memory cache each instance enforces it on its own.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RateLimitConfig {
    /// Master switch; defaults to true so authentication endpoints are
    /// protected out of the box.
    #[serde(default = "RateLimitConfig::default_enabled")]
    pub enabled: bool,
    /// What the shared limiter requires of a Redis cache's eviction setting;
    /// defaults to `require_no_eviction`, which refuses to start on a Redis
    /// that may evict rate-limit buckets.
    #[serde(default)]
    pub redis_eviction: RedisEvictionPolicy,
    /// Per-client-IP tier for the site's credential and auth-flow endpoints
    /// (login, registration, password and email flows, passkey login,
    /// external-auth flows); defaults to 2 seconds per request with a burst
    /// of 5. Also the thresholds of the per-username attempt bucket, which
    /// every password attempt (site and launcher) draws from.
    #[serde(
        default = "RateLimitConfig::default_auth",
        deserialize_with = "RateLimitConfig::deserialize_auth"
    )]
    pub auth: GcraLimitConfig,
    /// Per-client-IP tier for the launcher's password endpoints (Yggdrasil
    /// `authenticate` and `signout`); defaults to 1 second per request with a
    /// burst of 20. Players behind one address add accounts in launchers
    /// together, so it is looser than `auth`. Yggdrasil `refresh`, `validate`
    /// and `invalidate` are exempt, so launcher token traffic never reaches
    /// it.
    #[serde(
        default = "RateLimitConfig::default_yggdrasil_auth",
        deserialize_with = "RateLimitConfig::deserialize_yggdrasil_auth"
    )]
    pub yggdrasil_auth: GcraLimitConfig,
    /// Tier for unauthenticated public endpoints; defaults to 1 second per
    /// request with a burst of 30.
    #[serde(
        default = "RateLimitConfig::default_public",
        deserialize_with = "RateLimitConfig::deserialize_public"
    )]
    pub public: GcraLimitConfig,
    /// Tier for authenticated reads and writes, the admin API included;
    /// defaults to 1 second per request with a burst of 120.
    #[serde(
        default = "RateLimitConfig::default_api",
        deserialize_with = "RateLimitConfig::deserialize_api"
    )]
    pub api: GcraLimitConfig,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            enabled: Self::default_enabled(),
            redis_eviction: RedisEvictionPolicy::default(),
            auth: Self::default_auth(),
            yggdrasil_auth: Self::default_yggdrasil_auth(),
            public: Self::default_public(),
            api: Self::default_api(),
        }
    }
}

impl RateLimitConfig {
    fn default_enabled() -> bool {
        true
    }
    fn default_auth() -> GcraLimitConfig {
        DEFAULT_AUTH_TIER
    }
    fn default_yggdrasil_auth() -> GcraLimitConfig {
        DEFAULT_YGGDRASIL_AUTH_TIER
    }
    fn default_public() -> GcraLimitConfig {
        DEFAULT_PUBLIC_TIER
    }
    fn default_api() -> GcraLimitConfig {
        DEFAULT_API_TIER
    }

    // A tier section that sets only one field takes the other from that
    // tier's own default, so `[rate_limit.auth]` with just
    // `seconds_per_request` keeps the auth burst of 5 instead of a generic
    // field default.
    fn deserialize_auth<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<GcraLimitConfig, D::Error> {
        PartialRateLimitTier::deserialize(d)?.or(Self::default_auth())
    }
    fn deserialize_yggdrasil_auth<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<GcraLimitConfig, D::Error> {
        PartialRateLimitTier::deserialize(d)?.or(Self::default_yggdrasil_auth())
    }
    fn deserialize_public<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<GcraLimitConfig, D::Error> {
        PartialRateLimitTier::deserialize(d)?.or(Self::default_public())
    }
    fn deserialize_api<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<GcraLimitConfig, D::Error> {
        PartialRateLimitTier::deserialize(d)?.or(Self::default_api())
    }
}

/// A built-in tier default, evaluated at compile time so an invalid default
/// fails the build. Only the `DEFAULT_*_TIER` constants below call it.
#[expect(
    clippy::panic,
    reason = "evaluated at compile time; an invalid built-in default fails the build"
)]
const fn default_tier(seconds_per_request: u64, burst_size: u32) -> GcraLimitConfig {
    let (Some(seconds_per_request), Some(burst_size)) = (
        NonZeroU64::new(seconds_per_request),
        NonZeroU32::new(burst_size),
    ) else {
        panic!("a built-in rate limit default is zero");
    };
    match GcraLimitConfig::new(seconds_per_request, burst_size) {
        Ok(limit) => limit,
        Err(_) => panic!("a built-in rate limit default spans too long"),
    }
}

const DEFAULT_AUTH_TIER: GcraLimitConfig = default_tier(2, 5);
const DEFAULT_YGGDRASIL_AUTH_TIER: GcraLimitConfig = default_tier(1, 20);
const DEFAULT_PUBLIC_TIER: GcraLimitConfig = default_tier(1, 30);
const DEFAULT_API_TIER: GcraLimitConfig = default_tier(1, 120);

/// A tier section as written in the config file; omitted fields fall back to
/// the enclosing tier's default (see [`RateLimitConfig`]).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartialRateLimitTier {
    seconds_per_request: Option<NonZeroU64>,
    burst_size: Option<NonZeroU32>,
}

impl PartialRateLimitTier {
    /// Completes the section from `defaults` and checks the result is a
    /// limit GCRA can represent, so a bad tier refuses the configuration.
    fn or<E: serde::de::Error>(self, defaults: GcraLimitConfig) -> Result<GcraLimitConfig, E> {
        GcraLimitConfig::new(
            self.seconds_per_request
                .unwrap_or(defaults.seconds_per_request()),
            self.burst_size.unwrap_or(defaults.burst_size()),
        )
        .map_err(E::custom)
    }
}

impl ValidatableConfig for RateLimitConfig {
    /// Tier bounds are enforced while the tiers deserialize.
    fn validate(&self) -> aster_forge_config::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, RateLimitConfig};

    /// A file without `[rate_limit.yggdrasil_auth]` (every earlier release) takes the defaults.
    #[test]
    fn a_missing_yggdrasil_auth_tier_takes_its_defaults() {
        let config: Config = toml::from_str("[rate_limit.auth]\nburst_size = 7\n").unwrap();
        let tier = config.rate_limit.yggdrasil_auth;
        assert_eq!(
            (tier.seconds_per_request().get(), tier.burst_size().get()),
            (1, 20)
        );
        assert_eq!(config.rate_limit.auth.burst_size().get(), 7);
    }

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
            aster_forge_auth::credentials::DEFAULT_PASSWORD_HASH_MAX_CONCURRENCY
        );
    }

    /// A zero Argon2 budget is refused while the file is read, so the loader
    /// never hands back such a configuration.
    #[test]
    fn auth_section_rejects_zero_password_hash_concurrency() {
        let error =
            toml::from_str::<Config>("[auth]\npassword_hash_max_concurrency = 0\n").unwrap_err();
        assert!(
            error.to_string().contains("password_hash_max_concurrency"),
            "{error}"
        );
    }
}
