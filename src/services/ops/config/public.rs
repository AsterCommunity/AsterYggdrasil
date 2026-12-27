use crate::config::site_url;
use crate::runtime::{RuntimeConfigRuntimeState, SharedRuntimeState};
use aster_forge_auth::captcha::CaptchaRequirement;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

/// Cache-Control header served with public config responses; values may lag
/// up to a minute behind admin changes.
pub const PUBLIC_CONFIG_CACHE_CONTROL: &str = "public, max-age=60";

/// Site branding and registration entry points exposed to unauthenticated
/// visitors; every value falls back to its default when unset.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PublicBranding {
    /// Site title shown in the UI.
    pub title: String,
    /// Site description text.
    pub description: String,
    /// URL of the favicon image.
    pub favicon_url: String,
    /// URL of the dark-theme wordmark image.
    pub wordmark_dark_url: String,
    /// URL of the light-theme wordmark image.
    pub wordmark_light_url: String,
    /// Public site URLs advertised to visitors.
    pub site_urls: Vec<String>,
    /// Whether open registration is currently allowed.
    pub allow_user_registration: bool,
    /// Whether passkey login is offered on sign-in surfaces.
    pub passkey_login_enabled: bool,
    /// Whether a mailed link can go out: mail delivery and a public site URL (where the link
    /// points) are both configured. Without them the entry points that mail a link (a password
    /// reset, an email change) are not offered.
    pub mail_links_available: bool,
    /// Whether mail delivery is configured (an SMTP host and a from address). Without it, an
    /// external sign-in provider's "create the account after mail confirmation" takes effect as
    /// creating it at the first sign-in.
    pub mail_configured: bool,
}

/// Captcha policy as applied to each unauthenticated flow.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PublicCaptchaConfig {
    /// Whether any captcha backend is configured at all.
    pub enabled: bool,
    /// Whether the login flow requires a captcha token.
    pub login_required: bool,
    /// Whether the registration flow requires a captcha token.
    pub register_required: bool,
    /// Whether accepting an invitation requires a captcha token.
    pub invitation_accept_required: bool,
    /// Whether resending a registration activation email requires a captcha.
    pub register_activation_resend_required: bool,
}

/// Yggdrasil server metadata that is safe to expose publicly; drives
/// launcher-facing defaults and upload form limits.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PublicYggdrasilConfig {
    /// Display name of the authentication server.
    pub server_name: String,
    /// Domains whose owners may use the skin host, per Yggdrasil metadata.
    pub skin_domains: Vec<String>,
    /// Public API root URLs advertised by the server.
    pub public_base_urls: Vec<String>,
    /// Whether profile-name login is allowed alongside account login.
    pub allow_profile_name_login: bool,
    /// Whether users may upload skins through the service.
    pub allow_skin_upload: bool,
    /// Whether users may upload capes through the service.
    pub allow_cape_upload: bool,
    /// Maximum accepted texture upload size in bytes.
    pub max_texture_upload_bytes: u64,
    /// Maximum accepted texture image area in pixels.
    pub max_texture_pixels: u64,
}

/// Texture library visibility policy as seen by visitors.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PublicTextureLibraryConfig {
    /// Whether the public texture library exists at all.
    pub enabled: bool,
    /// Whether submissions appear only after moderator approval.
    pub review_required: bool,
}

/// The full public runtime configuration payload served to the frontend;
/// `version` lets clients detect schema changes.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub struct PublicFrontendConfig {
    /// Payload schema version; bumped on breaking shape changes.
    pub version: i32,
    /// Site branding and registration policy.
    pub branding: PublicBranding,
    /// Captcha requirements per flow.
    pub captcha: PublicCaptchaConfig,
    /// Yggdrasil server metadata and upload limits.
    pub yggdrasil: PublicYggdrasilConfig,
    /// Texture library visibility policy.
    pub texture_library: PublicTextureLibraryConfig,
    /// The cookie whose value the page sends back in `X-CSRF-Token` on unsafe requests: Forge
    /// names it for the request's origin (`__Host-` over HTTPS).
    pub csrf_cookie_name: String,
}

/// Projects the runtime config into the public branding view, applying
/// defaults for unset values.
pub fn get_public_branding(state: &impl RuntimeConfigRuntimeState) -> PublicBranding {
    let runtime_config = state.runtime_config();
    let auth_policy = runtime_config.auth();
    PublicBranding {
        title: runtime_config.branding().title.clone(),
        description: runtime_config.branding().description.clone(),
        favicon_url: runtime_config.branding().favicon_url.clone(),
        wordmark_dark_url: runtime_config.branding().wordmark_dark_url.clone(),
        wordmark_light_url: runtime_config.branding().wordmark_light_url.clone(),
        site_urls: site_url::public_site_urls(runtime_config),
        allow_user_registration: auth_policy.allow_user_registration,
        passkey_login_enabled: auth_policy.passkey_login_enabled,
        mail_links_available: mail_links_available(runtime_config),
        mail_configured: runtime_config.mail_settings().is_configured(),
    }
}

/// Whether a mailed link can go out: mail delivery is configured, and a public site URL for the
/// link to point at.
fn mail_links_available(runtime_config: &crate::config::RuntimeConfig) -> bool {
    runtime_config.mail_settings().is_configured()
        && !runtime_config.public_site_origins().as_slice().is_empty()
}

/// Projects the runtime config into the per-flow captcha requirements.
pub fn get_public_captcha_config(state: &impl RuntimeConfigRuntimeState) -> PublicCaptchaConfig {
    let policy = state.runtime_config().captcha();
    PublicCaptchaConfig {
        enabled: policy.enabled,
        login_required: policy.requires(CaptchaRequirement::Login),
        register_required: policy.requires(CaptchaRequirement::Register),
        invitation_accept_required: policy.requires(CaptchaRequirement::InvitationAccept),
        register_activation_resend_required: policy
            .requires(CaptchaRequirement::RegisterActivationResend),
    }
}

/// Projects the runtime config into the public Yggdrasil metadata and
/// upload limits.
pub fn get_public_yggdrasil_config(
    state: &impl RuntimeConfigRuntimeState,
) -> PublicYggdrasilConfig {
    let policy = state.runtime_config().yggdrasil();
    PublicYggdrasilConfig {
        server_name: policy.server_name.clone(),
        skin_domains: policy.skin_domains.clone(),
        public_base_urls: policy.public_base_urls.clone(),
        allow_profile_name_login: policy.allow_profile_name_login,
        allow_skin_upload: policy.allow_skin_upload,
        allow_cape_upload: policy.allow_cape_upload,
        max_texture_upload_bytes: policy.max_texture_upload_bytes,
        max_texture_pixels: policy.max_texture_pixels,
    }
}

/// Projects the runtime config into the public texture library policy.
pub fn get_public_texture_library_config(
    state: &impl RuntimeConfigRuntimeState,
) -> PublicTextureLibraryConfig {
    let policy = state.runtime_config().texture_library();
    PublicTextureLibraryConfig {
        enabled: policy.enabled,
        review_required: policy.review_required,
    }
}

/// Assembles the complete public config payload served to the frontend, with the CSRF cookie
/// name the request's origin gets.
pub fn get_public_frontend_config(
    state: &impl SharedRuntimeState,
    csrf_cookie_name: String,
) -> PublicFrontendConfig {
    PublicFrontendConfig {
        version: 1,
        branding: get_public_branding(state),
        captcha: get_public_captcha_config(state),
        yggdrasil: get_public_yggdrasil_config(state),
        texture_library: get_public_texture_library_config(state),
        csrf_cookie_name,
    }
}

#[cfg(test)]
mod tests;
