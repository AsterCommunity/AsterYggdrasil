//! The runtime configuration: the cache of the stored system settings and the values derived
//! from them.
//!
//! One read path: a setting is read with its typed key from [`RuntimeConfig::values`]
//! (`KEY.read(runtime_config.values())`), and a value several handlers read on every request is
//! a derived value built from those reads ([`DerivedConfig`]), which follows every change of the
//! cache and keeps its last good value while a stored value is refused. One reload path: the
//! reload subscription loads the stored rows into [`RuntimeConfig::values`]
//! (`replace`/`apply`/`remove` on the cache); the derived values follow by themselves.

use std::sync::Arc;

use aster_forge_config::system::{
    ConfigReadError, ConfigSource, DerivedConfig, Loaded, SyncConfigSnapshot, SyncRuntimeConfig,
    SystemConfigEntry,
};
use aster_forge_mail::MailRuntimeSettings;
use aster_forge_middleware::cors::RuntimeCorsPolicy;
use aster_forge_utils::avatar::GravatarBaseUrl;
use aster_forge_utils::url::PublicSiteOrigins;

use crate::config::audit::AuditLogRuntimeSettings;
use crate::config::auth_runtime::{
    RuntimeAuthPolicy, RuntimeCaptchaPolicy, RuntimeContactVerificationPolicy,
    RuntimeEmailCodeLoginPolicy,
};
use crate::config::branding::SiteBranding;
use crate::config::definitions::{CONFIG_REGISTRY, Product};
use crate::config::local_email_policy::LocalEmailPolicy;
use crate::config::mail::MailTemplates;
use crate::config::operations::RuntimeOperationsPolicy;
use crate::config::site_url::{GRAVATAR_BASE_URL, PUBLIC_SITE_URL};
use crate::config::texture_library::RuntimeTextureLibraryPolicy;
use crate::config::texture_preview::RuntimeTexturePreviewPolicy;
use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::config::{cors, mail};
use crate::errors::{AsterError, Result};

/// Fixed `iss` claim stamped into every JWT issued by this service.
pub const JWT_ISSUER: &str = "aster_yggdrasil";
/// Fixed `aud` claim stamped into every JWT issued by this service.
pub const JWT_AUDIENCE: &str = "aster_yggdrasil";

/// The cache of the stored system settings, typed by the product's registry.
pub type RuntimeValues = SyncRuntimeConfig<Product>;

/// The stored system settings and every value derived from them.
pub struct RuntimeConfig {
    values: Arc<RuntimeValues>,
    derived: Derived,
}

/// The values derived from the cache.
struct Derived {
    audit_log: DerivedConfig<AuditLogRuntimeSettings>,
    auth: DerivedConfig<RuntimeAuthPolicy>,
    contact_verification: DerivedConfig<RuntimeContactVerificationPolicy>,
    email_code_login: DerivedConfig<RuntimeEmailCodeLoginPolicy>,
    captcha: DerivedConfig<RuntimeCaptchaPolicy>,
    local_email_policy: DerivedConfig<LocalEmailPolicy>,
    cors: DerivedConfig<RuntimeCorsPolicy>,
    mail_settings: DerivedConfig<MailRuntimeSettings>,
    mail_templates: DerivedConfig<MailTemplates>,
    yggdrasil: DerivedConfig<RuntimeYggdrasilPolicy>,
    texture_library: DerivedConfig<RuntimeTextureLibraryPolicy>,
    texture_preview: DerivedConfig<RuntimeTexturePreviewPolicy>,
    branding: DerivedConfig<SiteBranding>,
    public_site_origins: DerivedConfig<PublicSiteOrigins>,
    gravatar_base_url: DerivedConfig<GravatarBaseUrl>,
    operations: DerivedConfig<RuntimeOperationsPolicy>,
}

impl RuntimeConfig {
    /// The runtime configuration of a starting instance, from the stored rows.
    ///
    /// Every stored value of a registered setting is checked as a write would check it (its
    /// type and its cross-field rules), and every derived value is built: a stored value that
    /// is refused refuses startup, naming its key and the rule, never the value.
    ///
    /// # Errors
    /// Returns a config error for the first stored value that is refused.
    pub fn load_at_startup(rows: Vec<SystemConfigEntry>) -> Result<Self> {
        let registered: Vec<(String, String)> = rows
            .iter()
            .filter(|row| {
                row.source == ConfigSource::System && CONFIG_REGISTRY.contains_key(&row.key)
            })
            .map(|row| (row.key.clone(), row.value.clone()))
            .collect();
        let loaded = RuntimeValues::load_at_startup(rows);
        let derived = Derived::build(&loaded).map_err(startup_refusal)?;
        let config = Self {
            values: loaded.into_config(),
            derived,
        };
        for (key, value) in &registered {
            CONFIG_REGISTRY
                .normalize_value(&*config.values, key, value)
                .map_err(|error| {
                    AsterError::config_error(format!(
                        "the stored system setting {key} is refused: {error}"
                    ))
                })?;
        }
        Ok(config)
    }

    /// The cache of the stored settings: read a setting with its typed key
    /// (`KEY.read(runtime_config.values())`), and load rows into it on a reload.
    #[must_use]
    pub fn values(&self) -> &Arc<RuntimeValues> {
        &self.values
    }

    /// The audit log switch and the recorded actions.
    #[must_use]
    pub fn audit_log(&self) -> Arc<AuditLogRuntimeSettings> {
        self.derived.audit_log.get()
    }

    /// The core account switches.
    #[must_use]
    pub fn auth(&self) -> Arc<RuntimeAuthPolicy> {
        self.derived.auth.get()
    }

    /// The email verification lifetimes and cooldowns.
    #[must_use]
    pub fn contact_verification(&self) -> Arc<RuntimeContactVerificationPolicy> {
        self.derived.contact_verification.get()
    }

    /// The email-code sign-in settings.
    #[must_use]
    pub fn email_code_login(&self) -> Arc<RuntimeEmailCodeLoginPolicy> {
        self.derived.email_code_login.get()
    }

    /// The CAPTCHA settings.
    #[must_use]
    pub fn captcha(&self) -> Arc<RuntimeCaptchaPolicy> {
        self.derived.captcha.get()
    }

    /// The local account email allowlist and blocklist.
    #[must_use]
    pub fn local_email_policy(&self) -> Arc<LocalEmailPolicy> {
        self.derived.local_email_policy.get()
    }

    /// The CORS policy, as Forge's CORS middleware takes it.
    #[must_use]
    pub fn cors_policy(&self) -> Arc<RuntimeCorsPolicy> {
        self.derived.cors.get()
    }

    /// The SMTP settings.
    #[must_use]
    pub fn mail_settings(&self) -> Arc<MailRuntimeSettings> {
        self.derived.mail_settings.get()
    }

    /// The mail templates' subjects and bodies.
    #[must_use]
    pub fn mail_templates(&self) -> Arc<MailTemplates> {
        self.derived.mail_templates.get()
    }

    /// The Yggdrasil protocol policy.
    #[must_use]
    pub fn yggdrasil(&self) -> Arc<RuntimeYggdrasilPolicy> {
        self.derived.yggdrasil.get()
    }

    /// The public texture library policy.
    #[must_use]
    pub fn texture_library(&self) -> Arc<RuntimeTextureLibraryPolicy> {
        self.derived.texture_library.get()
    }

    /// The texture preview rendering policy.
    #[must_use]
    pub fn texture_preview(&self) -> Arc<RuntimeTexturePreviewPolicy> {
        self.derived.texture_preview.get()
    }

    /// The branding, with the defaults in place of empty values.
    #[must_use]
    pub fn branding(&self) -> Arc<SiteBranding> {
        self.derived.branding.get()
    }

    /// The public site origins (`public_site_url`), in order.
    #[must_use]
    pub fn public_site_origins(&self) -> Arc<PublicSiteOrigins> {
        self.derived.public_site_origins.get()
    }

    /// The Gravatar base URL.
    #[must_use]
    pub fn gravatar_base_url(&self) -> Arc<GravatarBaseUrl> {
        self.derived.gravatar_base_url.get()
    }

    /// The background work settings.
    #[must_use]
    pub fn operations(&self) -> Arc<RuntimeOperationsPolicy> {
        self.derived.operations.get()
    }
}

impl Derived {
    fn build(loaded: &Loaded<Product>) -> std::result::Result<Self, ConfigReadError> {
        Ok(Self {
            audit_log: DerivedConfig::new(loaded, AuditLogRuntimeSettings::build)?,
            auth: DerivedConfig::new(loaded, RuntimeAuthPolicy::build)?,
            contact_verification: DerivedConfig::new(
                loaded,
                RuntimeContactVerificationPolicy::build,
            )?,
            email_code_login: DerivedConfig::new(loaded, RuntimeEmailCodeLoginPolicy::build)?,
            captcha: DerivedConfig::new(loaded, RuntimeCaptchaPolicy::build)?,
            local_email_policy: DerivedConfig::new(loaded, LocalEmailPolicy::build)?,
            cors: DerivedConfig::new(loaded, cors::build_cors_policy)?,
            mail_settings: DerivedConfig::new(loaded, mail::build_mail_settings)?,
            mail_templates: DerivedConfig::new(loaded, MailTemplates::build)?,
            yggdrasil: DerivedConfig::new(loaded, RuntimeYggdrasilPolicy::build)?,
            texture_library: DerivedConfig::new(loaded, RuntimeTextureLibraryPolicy::build)?,
            texture_preview: DerivedConfig::new(loaded, RuntimeTexturePreviewPolicy::build)?,
            branding: DerivedConfig::new(loaded, SiteBranding::build)?,
            public_site_origins: DerivedConfig::new(loaded, public_site_origins)?,
            gravatar_base_url: DerivedConfig::new(loaded, gravatar_base_url)?,
            operations: DerivedConfig::new(loaded, RuntimeOperationsPolicy::build)?,
        })
    }
}

fn public_site_origins(
    values: &SyncConfigSnapshot<Product>,
) -> std::result::Result<PublicSiteOrigins, ConfigReadError> {
    PUBLIC_SITE_URL.read(values)
}

fn gravatar_base_url(
    values: &SyncConfigSnapshot<Product>,
) -> std::result::Result<GravatarBaseUrl, ConfigReadError> {
    GRAVATAR_BASE_URL.read(values)
}

/// A stored value a derived value's build refused at startup.
fn startup_refusal(error: ConfigReadError) -> AsterError {
    AsterError::config_error(format!(
        "{error}: {}",
        std::error::Error::source(&error).map_or_else(String::new, ToString::to_string)
    ))
}

#[cfg(test)]
mod tests;
