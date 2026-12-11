//! The runtime system settings: one typed key per setting, declared in [`CONFIG_REGISTRY`].
//!
//! Each key carries the setting's type, which is its write check and its read
//! (`KEY.read(runtime_config.values())`), its default and its metadata. The types are the
//! domain modules' (`auth_runtime`, `yggdrasil`, `texture_preview`, ...) and Forge's; this file
//! only declares the keys.
//!
//! Every key is declared in the one `define_config_registry!` below: Forge's macro builds one
//! registry from one invocation, so the keys cannot be declared in the domain modules
//! themselves (reported to the Forge maintainers).

use aster_forge_auth::accounts::RegistrationWindow;
use aster_forge_auth::sessions::BearerSessions;
use aster_forge_auth::tokens::TokenLifetime;
use aster_forge_auth::verification::{CooldownPeriod, TokenTtl};
use aster_forge_config::system::SettingValue;
use aster_forge_mail::{
    DEFAULT_MAIL_SECURITY, DEFAULT_MAIL_SMTP_PORT, MailFromAddress, MailFromName, MailTemplateBody,
    MailTemplateSubject, SmtpHost, SmtpPort,
};
use aster_forge_utils::avatar::GravatarBaseUrl;
use aster_forge_utils::setting::{Bounded, FiniteF32, NonNegative, Positive, Switch};
use aster_forge_utils::url::PublicSiteOrigins;
use aster_forge_validation::email::policy::EmailPolicyList;

use crate::config::audit::{AuditRetentionDays, RecordedAuditActions};
use crate::config::auth_runtime::{
    CaptchaAttempts, CaptchaLength, CaptchaRenderPreset, CaptchaTtl,
};
use crate::config::branding::{
    BrandingAssetUrl, BrandingDescription, BrandingTitle, DEFAULT_BRANDING_DESCRIPTION,
    DEFAULT_BRANDING_FAVICON_URL, DEFAULT_BRANDING_TITLE,
};
use crate::config::cors::{
    CorsOrigins, check_credentials_against_origins, check_origins_against_credentials,
};
use crate::config::mail::{DEFAULT_MAIL_FROM_NAME, MailTemplate};
use crate::config::operations::{TaskAttempts, TaskRetentionHours};
use crate::config::texture_preview::{
    PreviewPixels, Supersampling, TexturePreviewBackground, TexturePreviewEngine,
    TexturePreviewQualityProfile,
};
use crate::config::yggdrasil::{
    DEFAULT_YGGDRASIL_MAX_ACTIVE_TOKENS, DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS,
    DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES, DEFAULT_YGGDRASIL_SERVER_NAME,
    DEFAULT_YGGDRASIL_TOKEN_TTL_DAYS, LauncherTokenDays, PublicBaseUrls, SignaturePrivateKeyPem,
    SignaturePublicKeyPem, SkinDomains, TexturePublicBaseUrl,
};

mod categories;

pub use categories::*;

/// A legacy key that once named the per-instance avatar directory; startup warns operators
/// who still have it instead of ignoring it silently.
pub const DEPRECATED_AVATAR_DIR_KEY: &str = "avatar_dir";

/// Stored keys that are no longer read; startup surfaces them to operators.
pub const DEPRECATED_SYSTEM_CONFIG_KEYS: &[&str] = &[DEPRECATED_AVATAR_DIR_KEY];

/// A built-in default given as its stored text, for a type with no constant constructor.
#[expect(
    clippy::panic,
    reason = "every built-in default is a constant text; the registry seed test parses each one"
)]
pub(crate) fn built_in<T: SettingValue>(stored: &'static str) -> T {
    stored
        .parse()
        .unwrap_or_else(|error| panic!("a built-in setting default does not parse: {error}"))
}

aster_forge_config::define_config_registry! {
    /// Every runtime system setting of AsterYggdrasil.
    pub static CONFIG_REGISTRY: ConfigRegistry<Product>;
    /// Public origins used to build externally visible application URLs.
    pub const PUBLIC_SITE_URL: PublicSiteOrigins = ("public_site_url", PublicSiteOrigins::default)
        .i18n("settings_item_public_site_url_label", "settings_item_public_site_url_desc")
        .in_category(CONFIG_CATEGORY_SITE_PUBLIC)
        .described("Public origins used to build externally visible application URLs");
    /// Application title shown in the embedded frontend.
    pub const BRANDING_TITLE: BrandingTitle = ("branding_title", || built_in(DEFAULT_BRANDING_TITLE))
        .i18n("settings_item_branding_title_label", "settings_item_branding_title_desc")
        .in_category(CONFIG_CATEGORY_SITE_BRANDING)
        .described("Application title shown in the embedded frontend");
    /// Short application description shown in public UI contexts.
    pub const BRANDING_DESCRIPTION: BrandingDescription = ("branding_description", || built_in(DEFAULT_BRANDING_DESCRIPTION))
        .i18n("settings_item_branding_description_label", "settings_item_branding_description_desc")
        .in_category(CONFIG_CATEGORY_SITE_BRANDING)
        .described("Short application description shown in public UI contexts");
    /// Favicon URL for the embedded frontend.
    pub const BRANDING_FAVICON_URL: BrandingAssetUrl = ("branding_favicon_url", || built_in(DEFAULT_BRANDING_FAVICON_URL))
        .i18n("settings_item_branding_favicon_url_label", "settings_item_branding_favicon_url_desc")
        .in_category(CONFIG_CATEGORY_SITE_BRANDING)
        .described("Favicon URL for the embedded frontend");
    /// Optional dark wordmark URL for branded frontend shells.
    pub const BRANDING_WORDMARK_DARK_URL: BrandingAssetUrl = ("branding_wordmark_dark_url", BrandingAssetUrl::default)
        .i18n("settings_item_branding_wordmark_dark_url_label", "settings_item_branding_wordmark_dark_url_desc")
        .in_category(CONFIG_CATEGORY_SITE_BRANDING)
        .described("Optional dark wordmark URL for branded frontend shells");
    /// Optional light wordmark URL for branded frontend shells.
    pub const BRANDING_WORDMARK_LIGHT_URL: BrandingAssetUrl = ("branding_wordmark_light_url", BrandingAssetUrl::default)
        .i18n("settings_item_branding_wordmark_light_url_label", "settings_item_branding_wordmark_light_url_desc")
        .in_category(CONFIG_CATEGORY_SITE_BRANDING)
        .described("Optional light wordmark URL for branded frontend shells");
    /// Whether authentication cookies require HTTPS.
    pub const AUTH_COOKIE_SECURE: Switch = ("auth_cookie_secure", || Switch::from(true))
        .i18n("settings_item_auth_cookie_secure_label", "settings_item_auth_cookie_secure_desc")
        .in_category(CONFIG_CATEGORY_AUTH_SESSION)
        .described("Whether authentication cookies require HTTPS");
    /// Access token lifetime in seconds.
    pub const AUTH_ACCESS_TOKEN_TTL_SECS: TokenLifetime = ("auth_access_token_ttl_secs", TokenLifetime::secs::<900>)
        .i18n("settings_item_auth_access_token_ttl_secs_label", "settings_item_auth_access_token_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_SESSION)
        .described("Access token lifetime in seconds");
    /// Refresh token lifetime in seconds.
    pub const AUTH_REFRESH_TOKEN_TTL_SECS: TokenLifetime = ("auth_refresh_token_ttl_secs", TokenLifetime::secs::<604_800>)
        .i18n("settings_item_auth_refresh_token_ttl_secs_label", "settings_item_auth_refresh_token_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_SESSION)
        .described("Refresh token lifetime in seconds");
    /// Allow users to register after the initial setup.
    pub const AUTH_ALLOW_USER_REGISTRATION: Switch = ("auth_allow_user_registration", || Switch::from(true))
        .i18n("settings_item_auth_allow_user_registration_label", "settings_item_auth_allow_user_registration_desc")
        .in_category(CONFIG_CATEGORY_AUTH_REGISTRATION)
        .described("Allow users to register after the initial setup");
    /// Require activation before newly registered users can sign in.
    pub const AUTH_REGISTER_ACTIVATION_ENABLED: Switch = ("auth_register_activation_enabled", || Switch::from(false))
        .i18n("settings_item_auth_register_activation_enabled_label", "settings_item_auth_register_activation_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUTH_REGISTRATION)
        .described("Require activation before newly registered users can sign in");
    /// How long a registration waits for its activation, in seconds (10 minutes to 30 days).
    /// Forge's account store reads it once at startup, so a change applies after a restart.
    pub const AUTH_REGISTER_ACTIVATION_TTL_SECS: RegistrationWindow = ("auth_register_activation_ttl_secs", RegistrationWindow::secs::<86_400>)
        .i18n("settings_item_auth_register_activation_ttl_secs_label", "settings_item_auth_register_activation_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_REGISTRATION)
        .described("How long a registration waits for its activation, in seconds (600 to 2592000); applies after a restart")
        .restart_required();
    /// User invitation token lifetime in seconds.
    pub const AUTH_USER_INVITATION_TTL_SECS: TokenTtl = ("auth_user_invitation_ttl_secs", TokenTtl::secs::<604_800>)
        .i18n("settings_item_auth_user_invitation_ttl_secs_label", "settings_item_auth_user_invitation_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_REGISTRATION)
        .described("User invitation token lifetime in seconds");
    /// Contact change confirmation token lifetime in seconds.
    pub const AUTH_CONTACT_CHANGE_TTL_SECS: TokenTtl = ("auth_contact_change_ttl_secs", TokenTtl::secs::<86_400>)
        .i18n("settings_item_auth_contact_change_ttl_secs_label", "settings_item_auth_contact_change_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_RECOVERY)
        .described("Contact change confirmation token lifetime in seconds");
    /// Password reset token lifetime in seconds.
    pub const AUTH_PASSWORD_RESET_TTL_SECS: TokenTtl = ("auth_password_reset_ttl_secs", TokenTtl::secs::<3_600>)
        .i18n("settings_item_auth_password_reset_ttl_secs_label", "settings_item_auth_password_reset_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_RECOVERY)
        .described("Password reset token lifetime in seconds");
    /// Minimum cooldown between contact verification sends in seconds.
    pub const AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS: CooldownPeriod = ("auth_contact_verification_resend_cooldown_secs", CooldownPeriod::secs::<60>)
        .i18n("settings_item_auth_contact_verification_resend_cooldown_secs_label", "settings_item_auth_contact_verification_resend_cooldown_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_RECOVERY)
        .described("Minimum cooldown between contact verification sends in seconds");
    /// Minimum cooldown between password reset requests in seconds.
    pub const AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS: CooldownPeriod = ("auth_password_reset_request_cooldown_secs", CooldownPeriod::secs::<60>)
        .i18n("settings_item_auth_password_reset_request_cooldown_secs_label", "settings_item_auth_password_reset_request_cooldown_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_RECOVERY)
        .described("Minimum cooldown between password reset requests in seconds");
    /// Enable email code login when mail plumbing is provided by the project.
    pub const AUTH_EMAIL_CODE_LOGIN_ENABLED: Switch = ("auth_email_code_login_enabled", || Switch::from(false))
        .i18n("settings_item_auth_email_code_login_enabled_label", "settings_item_auth_email_code_login_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Enable email code login when mail plumbing is provided by the project");
    /// Enable passkey login when passkey plumbing is provided by the project.
    pub const AUTH_PASSKEY_LOGIN_ENABLED: Switch = ("auth_passkey_login_enabled", || Switch::from(true))
        .i18n("settings_item_auth_passkey_login_enabled_label", "settings_item_auth_passkey_login_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Enable passkey login when passkey plumbing is provided by the project");
    /// Enable visual captcha challenges for selected public authentication flows.
    pub const AUTH_CAPTCHA_ENABLED: Switch = ("auth_captcha_enabled", || Switch::from(false))
        .i18n("settings_item_auth_captcha_enabled_label", "settings_item_auth_captcha_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Enable visual captcha challenges for selected public authentication flows");
    /// Require captcha verification for local password login when captcha is enabled.
    pub const AUTH_CAPTCHA_LOGIN_REQUIRED: Switch = ("auth_captcha_login_required", || Switch::from(true))
        .i18n("settings_item_auth_captcha_login_required_label", "settings_item_auth_captcha_login_required_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Require captcha verification for local password login when captcha is enabled");
    /// Require captcha verification for public self-registration when captcha is enabled.
    pub const AUTH_CAPTCHA_REGISTER_REQUIRED: Switch = ("auth_captcha_register_required", || Switch::from(true))
        .i18n("settings_item_auth_captcha_register_required_label", "settings_item_auth_captcha_register_required_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Require captcha verification for public self-registration when captcha is enabled");
    /// Require captcha verification when accepting a user invitation.
    pub const AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED: Switch = ("auth_captcha_invitation_accept_required", || Switch::from(true))
        .i18n("settings_item_auth_captcha_invitation_accept_required_label", "settings_item_auth_captcha_invitation_accept_required_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Require captcha verification when accepting a user invitation");
    /// Require captcha verification before resending registration activation email.
    pub const AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED: Switch = ("auth_captcha_register_activation_resend_required", || Switch::from(true))
        .i18n("settings_item_auth_captcha_register_activation_resend_required_label", "settings_item_auth_captcha_register_activation_resend_required_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Require captcha verification before resending registration activation email");
    /// Captcha rendering preset controlling distortion and visual noise.
    pub const AUTH_CAPTCHA_PRESET: CaptchaRenderPreset = ("auth_captcha_preset", || CaptchaRenderPreset::Balanced)
        .i18n("settings_item_auth_captcha_preset_label", "settings_item_auth_captcha_preset_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Captcha rendering preset controlling distortion and visual noise");
    /// Captcha challenge lifetime in seconds.
    pub const AUTH_CAPTCHA_TTL_SECS: CaptchaTtl = ("auth_captcha_ttl_secs", CaptchaTtl::secs::<120>)
        .i18n("settings_item_auth_captcha_ttl_secs_label", "settings_item_auth_captcha_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Captcha challenge lifetime in seconds");
    /// Number of characters in generated captcha challenges.
    pub const AUTH_CAPTCHA_LENGTH: CaptchaLength = ("auth_captcha_length", CaptchaLength::new::<5>)
        .i18n("settings_item_auth_captcha_length_label", "settings_item_auth_captcha_length_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Number of characters in generated captcha challenges");
    /// Maximum answer attempts before a captcha challenge is consumed.
    pub const AUTH_CAPTCHA_MAX_ATTEMPTS: CaptchaAttempts = ("auth_captcha_max_attempts", CaptchaAttempts::new::<3>)
        .i18n("settings_item_auth_captcha_max_attempts_label", "settings_item_auth_captcha_max_attempts_desc")
        .in_category(CONFIG_CATEGORY_AUTH_CAPTCHA)
        .described("Maximum answer attempts before a captcha challenge is consumed");
    /// Allow email code fallback for TOTP challenges.
    pub const AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK: Switch = ("auth_email_code_login_allow_totp_fallback", || Switch::from(false))
        .i18n("settings_item_auth_email_code_login_allow_totp_fallback_label", "settings_item_auth_email_code_login_allow_totp_fallback_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Allow email code fallback for TOTP challenges");
    /// Email login code lifetime in seconds.
    pub const AUTH_EMAIL_CODE_LOGIN_TTL_SECS: TokenTtl = ("auth_email_code_login_ttl_secs", TokenTtl::secs::<600>)
        .i18n("settings_item_auth_email_code_login_ttl_secs_label", "settings_item_auth_email_code_login_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Email login code lifetime in seconds");
    /// Minimum cooldown between email login code sends in seconds.
    pub const AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS: CooldownPeriod = ("auth_email_code_login_resend_cooldown_secs", CooldownPeriod::secs::<60>)
        .i18n("settings_item_auth_email_code_login_resend_cooldown_secs_label", "settings_item_auth_email_code_login_resend_cooldown_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Minimum cooldown between email login code sends in seconds");
    /// Allowed local-account email addresses and exact ASCII domains. Empty means no allowlist restriction.
    pub const AUTH_LOCAL_EMAIL_ALLOWLIST: EmailPolicyList = ("auth_local_email_allowlist", EmailPolicyList::default)
        .i18n("settings_item_auth_local_email_allowlist_label", "settings_item_auth_local_email_allowlist_desc")
        .in_category(CONFIG_CATEGORY_AUTH_EMAIL_POLICY)
        .described("Allowed local-account email addresses and exact ASCII domains. Empty means no allowlist restriction");
    /// Blocked local-account email addresses and exact ASCII domains. Blocklist wins over allowlist.
    pub const AUTH_LOCAL_EMAIL_BLOCKLIST: EmailPolicyList = ("auth_local_email_blocklist", EmailPolicyList::default)
        .i18n("settings_item_auth_local_email_blocklist_label", "settings_item_auth_local_email_blocklist_desc")
        .in_category(CONFIG_CATEGORY_AUTH_EMAIL_POLICY)
        .described("Blocked local-account email addresses and exact ASCII domains. Blocklist wins over allowlist");
    /// Gravatar avatar base URL; change to a proxy or mirror if needed.
    pub const GRAVATAR_BASE_URL: GravatarBaseUrl = ("gravatar_base_url", GravatarBaseUrl::default)
        .i18n("settings_item_gravatar_base_url_label", "settings_item_gravatar_base_url_desc")
        .in_category(CONFIG_CATEGORY_USER_AVATAR)
        .described("Gravatar avatar base URL; change to a proxy or mirror if needed");
    /// Enable runtime CORS handling for cross-origin browser requests.
    pub const CORS_ENABLED: bool = ("cors_enabled", || false)
        .i18n("settings_item_cors_enabled_label", "settings_item_cors_enabled_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Enable runtime CORS handling for cross-origin browser requests");
    /// Comma-separated CORS origin whitelist.
    pub const CORS_ALLOWED_ORIGINS: CorsOrigins = ("cors_allowed_origins", CorsOrigins::default)
        .i18n("settings_item_cors_allowed_origins_label", "settings_item_cors_allowed_origins_desc")
        .in_category(CONFIG_CATEGORY_NETWORK_CORS)
        .described("Comma-separated CORS origin whitelist")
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
    /// Enable audit log recording.
    pub const AUDIT_LOG_ENABLED: Switch = ("audit_log_enabled", || Switch::from(true))
        .i18n("settings_item_audit_log_enabled_label", "settings_item_audit_log_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUDIT_LOG)
        .described("Enable audit log recording");
    /// Audit log retention in days.
    pub const AUDIT_LOG_RETENTION_DAYS: AuditRetentionDays = ("audit_log_retention_days", AuditRetentionDays::new::<180>)
        .i18n("settings_item_audit_log_retention_days_label", "settings_item_audit_log_retention_days_desc")
        .in_category(CONFIG_CATEGORY_AUDIT_LOG)
        .described("Audit log retention in days");
    /// Audit action allowlist stored as a JSON string array.
    pub const AUDIT_LOG_RECORDED_ACTIONS: RecordedAuditActions = ("audit_log_recorded_actions", RecordedAuditActions::all)
        .i18n("settings_item_audit_log_recorded_actions_label", "settings_item_audit_log_recorded_actions_desc")
        .in_category(CONFIG_CATEGORY_AUDIT_LOG)
        .described("Audit action allowlist stored as a JSON string array");
    /// SMTP server hostname used for transactional email delivery.
    pub const MAIL_SMTP_HOST: SmtpHost = ("mail_smtp_host", SmtpHost::default)
        .i18n("settings_item_mail_smtp_host_label", "settings_item_mail_smtp_host_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP server hostname used for transactional email delivery");
    /// SMTP server port used for transactional email delivery.
    pub const MAIL_SMTP_PORT: SmtpPort = ("mail_smtp_port", || DEFAULT_MAIL_SMTP_PORT)
        .i18n("settings_item_mail_smtp_port_label", "settings_item_mail_smtp_port_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP server port used for transactional email delivery");
    /// SMTP username for authenticated mail delivery.
    pub const MAIL_SMTP_USERNAME: String = ("mail_smtp_username", String::new)
        .i18n("settings_item_mail_smtp_username_label", "settings_item_mail_smtp_username_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP username for authenticated mail delivery");
    /// SMTP password for authenticated mail delivery.
    pub const MAIL_SMTP_PASSWORD: String = ("mail_smtp_password", String::new)
        .i18n("settings_item_mail_smtp_password_label", "settings_item_mail_smtp_password_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("SMTP password for authenticated mail delivery")
        .sensitive();
    /// From address used for transactional email delivery.
    pub const MAIL_FROM_ADDRESS: MailFromAddress = ("mail_from_address", MailFromAddress::default)
        .i18n("settings_item_mail_from_address_label", "settings_item_mail_from_address_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("From address used for transactional email delivery");
    /// Display name used for transactional email delivery.
    pub const MAIL_FROM_NAME: MailFromName = ("mail_from_name", || built_in(DEFAULT_MAIL_FROM_NAME))
        .i18n("settings_item_mail_from_name_label", "settings_item_mail_from_name_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("Display name used for transactional email delivery");
    /// Whether SMTP uses encryption. Port 465 uses implicit TLS; other ports use STARTTLS when enabled.
    pub const MAIL_SECURITY: Switch = ("mail_security", || Switch::from(DEFAULT_MAIL_SECURITY))
        .i18n("settings_item_mail_security_label", "settings_item_mail_security_desc")
        .in_category(CONFIG_CATEGORY_MAIL_CONFIG)
        .described("Whether SMTP uses encryption. Port 465 uses implicit TLS; other ports use STARTTLS when enabled");
    /// Subject template for registration activation emails.
    pub const MAIL_TEMPLATE_REGISTER_ACTIVATION_SUBJECT: MailTemplateSubject = ("mail_template_register_activation_subject", || MailTemplate::RegisterActivation.default_subject())
        .i18n("settings_item_mail_template_register_activation_subject_label", "settings_item_mail_template_register_activation_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for registration activation emails");
    /// HTML template for registration activation emails.
    pub const MAIL_TEMPLATE_REGISTER_ACTIVATION_HTML: MailTemplateBody = ("mail_template_register_activation_html", || MailTemplate::RegisterActivation.default_body())
        .i18n("settings_item_mail_template_register_activation_html_label", "settings_item_mail_template_register_activation_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for registration activation emails");
    /// Subject template for contact change confirmation emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_SUBJECT: MailTemplateSubject = ("mail_template_contact_change_confirmation_subject", || MailTemplate::ContactChangeConfirmation.default_subject())
        .i18n("settings_item_mail_template_contact_change_confirmation_subject_label", "settings_item_mail_template_contact_change_confirmation_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for contact change confirmation emails");
    /// HTML template for contact change confirmation emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_CONFIRMATION_HTML: MailTemplateBody = ("mail_template_contact_change_confirmation_html", || MailTemplate::ContactChangeConfirmation.default_body())
        .i18n("settings_item_mail_template_contact_change_confirmation_html_label", "settings_item_mail_template_contact_change_confirmation_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for contact change confirmation emails");
    /// Subject template for password reset emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_SUBJECT: MailTemplateSubject = ("mail_template_password_reset_subject", || MailTemplate::PasswordReset.default_subject())
        .i18n("settings_item_mail_template_password_reset_subject_label", "settings_item_mail_template_password_reset_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for password reset emails");
    /// HTML template for password reset emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_HTML: MailTemplateBody = ("mail_template_password_reset_html", || MailTemplate::PasswordReset.default_body())
        .i18n("settings_item_mail_template_password_reset_html_label", "settings_item_mail_template_password_reset_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for password reset emails");
    /// Subject template for password reset notice emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_SUBJECT: MailTemplateSubject = ("mail_template_password_reset_notice_subject", || MailTemplate::PasswordResetNotice.default_subject())
        .i18n("settings_item_mail_template_password_reset_notice_subject_label", "settings_item_mail_template_password_reset_notice_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for password reset notice emails");
    /// HTML template for password reset notice emails.
    pub const MAIL_TEMPLATE_PASSWORD_RESET_NOTICE_HTML: MailTemplateBody = ("mail_template_password_reset_notice_html", || MailTemplate::PasswordResetNotice.default_body())
        .i18n("settings_item_mail_template_password_reset_notice_html_label", "settings_item_mail_template_password_reset_notice_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for password reset notice emails");
    /// Subject template for contact change notice emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_SUBJECT: MailTemplateSubject = ("mail_template_contact_change_notice_subject", || MailTemplate::ContactChangeNotice.default_subject())
        .i18n("settings_item_mail_template_contact_change_notice_subject_label", "settings_item_mail_template_contact_change_notice_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for contact change notice emails");
    /// HTML template for contact change notice emails.
    pub const MAIL_TEMPLATE_CONTACT_CHANGE_NOTICE_HTML: MailTemplateBody = ("mail_template_contact_change_notice_html", || MailTemplate::ContactChangeNotice.default_body())
        .i18n("settings_item_mail_template_contact_change_notice_html_label", "settings_item_mail_template_contact_change_notice_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for contact change notice emails");
    /// Subject template for external auth email verification emails.
    pub const MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_SUBJECT: MailTemplateSubject = ("mail_template_external_auth_email_verification_subject", || MailTemplate::ExternalAuthEmailVerification.default_subject())
        .i18n("settings_item_mail_template_external_auth_email_verification_subject_label", "settings_item_mail_template_external_auth_email_verification_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for external auth email verification emails");
    /// HTML template for external auth email verification emails.
    pub const MAIL_TEMPLATE_EXTERNAL_AUTH_EMAIL_VERIFICATION_HTML: MailTemplateBody = ("mail_template_external_auth_email_verification_html", || MailTemplate::ExternalAuthEmailVerification.default_body())
        .i18n("settings_item_mail_template_external_auth_email_verification_html_label", "settings_item_mail_template_external_auth_email_verification_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for external auth email verification emails");
    /// Subject template for login email code messages.
    pub const MAIL_TEMPLATE_LOGIN_EMAIL_CODE_SUBJECT: MailTemplateSubject = ("mail_template_login_email_code_subject", || MailTemplate::LoginEmailCode.default_subject())
        .i18n("settings_item_mail_template_login_email_code_subject_label", "settings_item_mail_template_login_email_code_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for login email code messages");
    /// HTML template for login email code messages.
    pub const MAIL_TEMPLATE_LOGIN_EMAIL_CODE_HTML: MailTemplateBody = ("mail_template_login_email_code_html", || MailTemplate::LoginEmailCode.default_body())
        .i18n("settings_item_mail_template_login_email_code_html_label", "settings_item_mail_template_login_email_code_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for login email code messages");
    /// Subject template for user invitation emails.
    pub const MAIL_TEMPLATE_USER_INVITATION_SUBJECT: MailTemplateSubject = ("mail_template_user_invitation_subject", || MailTemplate::UserInvitation.default_subject())
        .i18n("settings_item_mail_template_user_invitation_subject_label", "settings_item_mail_template_user_invitation_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for user invitation emails");
    /// HTML template for user invitation emails.
    pub const MAIL_TEMPLATE_USER_INVITATION_HTML: MailTemplateBody = ("mail_template_user_invitation_html", || MailTemplate::UserInvitation.default_body())
        .i18n("settings_item_mail_template_user_invitation_html_label", "settings_item_mail_template_user_invitation_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for user invitation emails");
    /// Subject template for the notice that an address is already in use.
    pub const MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_SUBJECT: MailTemplateSubject = ("mail_template_email_address_in_use_subject", || MailTemplate::EmailAddressInUse.default_subject())
        .i18n("settings_item_mail_template_email_address_in_use_subject_label", "settings_item_mail_template_email_address_in_use_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for the notice that an address is already in use");
    /// HTML template for the notice that an address is already in use.
    pub const MAIL_TEMPLATE_EMAIL_ADDRESS_IN_USE_HTML: MailTemplateBody = ("mail_template_email_address_in_use_html", || MailTemplate::EmailAddressInUse.default_body())
        .i18n("settings_item_mail_template_email_address_in_use_html_label", "settings_item_mail_template_email_address_in_use_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for the notice that an address is already in use");
    /// Subject template for the notice of a new way to sign in.
    pub const MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_SUBJECT: MailTemplateSubject = ("mail_template_sign_in_method_added_subject", || MailTemplate::SignInMethodAdded.default_subject())
        .i18n("settings_item_mail_template_sign_in_method_added_subject_label", "settings_item_mail_template_sign_in_method_added_subject_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("Subject template for the notice of a new way to sign in");
    /// HTML template for the notice of a new way to sign in.
    pub const MAIL_TEMPLATE_SIGN_IN_METHOD_ADDED_HTML: MailTemplateBody = ("mail_template_sign_in_method_added_html", || MailTemplate::SignInMethodAdded.default_body())
        .i18n("settings_item_mail_template_sign_in_method_added_html_label", "settings_item_mail_template_sign_in_method_added_html_desc")
        .in_category(CONFIG_CATEGORY_MAIL_TEMPLATE)
        .described("HTML template for the notice of a new way to sign in");
    /// Server name exposed in authlib-injector metadata.
    pub const YGGDRASIL_SERVER_NAME: String = ("yggdrasil_server_name", || DEFAULT_YGGDRASIL_SERVER_NAME.to_owned())
        .i18n("settings_item_yggdrasil_server_name_label", "settings_item_yggdrasil_server_name_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_METADATA)
        .described("Server name exposed in authlib-injector metadata");
    /// Allow launcher login using Minecraft profile names.
    pub const YGGDRASIL_ALLOW_PROFILE_NAME_LOGIN: Switch = ("yggdrasil_allow_profile_name_login", || Switch::from(true))
        .i18n("settings_item_yggdrasil_allow_profile_name_login_label", "settings_item_yggdrasil_allow_profile_name_login_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_AUTH)
        .described("Allow launcher login using Minecraft profile names");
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
        .described("PEM public key exposed in authlib-injector metadata when no signing private key is configured; when a private key exists, metadata derives the public key from it");
    /// PEM RSA private key used to sign Yggdrasil texture properties. Rotate via config action; new profile/hasJoined responses are signed with the current key.
    pub const YGGDRASIL_SIGNATURE_PRIVATE_KEY: SignaturePrivateKeyPem = ("yggdrasil_signature_private_key", SignaturePrivateKeyPem::default)
        .i18n("settings_item_yggdrasil_signature_private_key_label", "settings_item_yggdrasil_signature_private_key_desc")
        .in_category(CONFIG_CATEGORY_YGGDRASIL_SIGNING)
        .described("PEM RSA private key used to sign Yggdrasil texture properties. Rotate via config action; new profile/hasJoined responses are signed with the current key")
        .sensitive();
    /// Enable the public texture library and related user submission controls.
    pub const TEXTURE_LIBRARY_ENABLED: Switch = ("texture_library_enabled", || Switch::from(true))
        .i18n("settings_item_texture_library_enabled_label", "settings_item_texture_library_enabled_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_LIBRARY)
        .described("Enable the public texture library and related user submission controls");
    /// Require administrator review before submitted wardrobe textures are published to the public library.
    pub const TEXTURE_LIBRARY_REVIEW_REQUIRED: Switch = ("texture_library_review_required", || Switch::from(true))
        .i18n("settings_item_texture_library_review_required_label", "settings_item_texture_library_review_required_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_LIBRARY)
        .described("Require administrator review before submitted wardrobe textures are published to the public library");
    /// Texture preview render engine: skin-3d or skin-2d.
    pub const TEXTURE_PREVIEW_ENGINE: TexturePreviewEngine = ("texture_preview_engine", || TexturePreviewEngine::Skin3d)
        .i18n("settings_item_texture_preview_engine_label", "settings_item_texture_preview_engine_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Texture preview render engine: skin-3d or skin-2d");
    /// 3D texture preview quality profile: fast, default, or quality.
    pub const TEXTURE_PREVIEW_PROFILE: TexturePreviewQualityProfile = ("texture_preview_profile", || TexturePreviewQualityProfile::Default)
        .i18n("settings_item_texture_preview_profile_label", "settings_item_texture_preview_profile_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview quality profile: fast, default, or quality");
    /// Rendered texture preview width in pixels.
    pub const TEXTURE_PREVIEW_WIDTH: PreviewPixels = ("texture_preview_width", PreviewPixels::new::<430>)
        .i18n("settings_item_texture_preview_width_label", "settings_item_texture_preview_width_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Rendered texture preview width in pixels");
    /// Rendered texture preview height in pixels.
    pub const TEXTURE_PREVIEW_HEIGHT: PreviewPixels = ("texture_preview_height", PreviewPixels::new::<430>)
        .i18n("settings_item_texture_preview_height_label", "settings_item_texture_preview_height_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Rendered texture preview height in pixels");
    /// Texture preview background: transparent, none, white, black, #RRGGBB, or #RRGGBBAA.
    pub const TEXTURE_PREVIEW_BACKGROUND: TexturePreviewBackground = ("texture_preview_background", TexturePreviewBackground::default)
        .i18n("settings_item_texture_preview_background_label", "settings_item_texture_preview_background_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Texture preview background: transparent, none, white, black, #RRGGBB, or #RRGGBBAA");
    /// Whether texture previews render skin second-layer regions.
    pub const TEXTURE_PREVIEW_SHOW_OUTER_LAYER: Switch = ("texture_preview_show_outer_layer", || Switch::from(true))
        .i18n("settings_item_texture_preview_show_outer_layer_label", "settings_item_texture_preview_show_outer_layer_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Whether texture previews render skin second-layer regions");
    /// 3D texture preview orthographic scale.
    pub const TEXTURE_PREVIEW_3D_SCALE: FiniteF32 = ("texture_preview_3d_scale", || built_in("11.5"))
        .i18n("settings_item_texture_preview_3d_scale_label", "settings_item_texture_preview_3d_scale_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview orthographic scale");
    /// 3D texture preview camera pitch in degrees.
    pub const TEXTURE_PREVIEW_3D_PITCH: FiniteF32 = ("texture_preview_3d_pitch", || built_in("30"))
        .i18n("settings_item_texture_preview_3d_pitch_label", "settings_item_texture_preview_3d_pitch_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview camera pitch in degrees");
    /// 3D texture preview front view yaw in degrees.
    pub const TEXTURE_PREVIEW_3D_FRONT_YAW: FiniteF32 = ("texture_preview_3d_front_yaw", || built_in("-45"))
        .i18n("settings_item_texture_preview_3d_front_yaw_label", "settings_item_texture_preview_3d_front_yaw_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview front view yaw in degrees");
    /// 3D texture preview back view yaw in degrees.
    pub const TEXTURE_PREVIEW_3D_BACK_YAW: FiniteF32 = ("texture_preview_3d_back_yaw", || built_in("135"))
        .i18n("settings_item_texture_preview_3d_back_yaw_label", "settings_item_texture_preview_3d_back_yaw_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview back view yaw in degrees");
    /// 3D texture preview spacing between front and back views.
    pub const TEXTURE_PREVIEW_3D_SPACING: FiniteF32 = ("texture_preview_3d_spacing", || built_in("35"))
        .i18n("settings_item_texture_preview_3d_spacing_label", "settings_item_texture_preview_3d_spacing_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview spacing between front and back views");
    /// 3D texture preview horizontal offset in pixels.
    pub const TEXTURE_PREVIEW_3D_X_OFFSET: FiniteF32 = ("texture_preview_3d_x_offset", || built_in("0"))
        .i18n("settings_item_texture_preview_3d_x_offset_label", "settings_item_texture_preview_3d_x_offset_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview horizontal offset in pixels");
    /// 3D texture preview vertical offset in pixels.
    pub const TEXTURE_PREVIEW_3D_Y_OFFSET: FiniteF32 = ("texture_preview_3d_y_offset", || built_in("-24"))
        .i18n("settings_item_texture_preview_3d_y_offset_label", "settings_item_texture_preview_3d_y_offset_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview vertical offset in pixels");
    /// 3D texture preview vertical center anchor ratio.
    pub const TEXTURE_PREVIEW_3D_CENTER_Y: FiniteF32 = ("texture_preview_3d_center_y", || built_in("0.56"))
        .i18n("settings_item_texture_preview_3d_center_y_label", "settings_item_texture_preview_3d_center_y_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview vertical center anchor ratio");
    /// 3D texture preview supersampling factor from 1 to 4.
    pub const TEXTURE_PREVIEW_3D_SUPERSAMPLING: Supersampling = ("texture_preview_3d_supersampling", Supersampling::new::<2>)
        .i18n("settings_item_texture_preview_3d_supersampling_label", "settings_item_texture_preview_3d_supersampling_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview supersampling factor from 1 to 4");
    /// 2D texture preview padding in pixels.
    pub const TEXTURE_PREVIEW_2D_PADDING: PreviewPixels = ("texture_preview_2d_padding", PreviewPixels::new::<24>)
        .i18n("settings_item_texture_preview_2d_padding_label", "settings_item_texture_preview_2d_padding_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("2D texture preview padding in pixels");
    /// 2D texture preview spacing between front and back views.
    pub const TEXTURE_PREVIEW_2D_SPACING: PreviewPixels = ("texture_preview_2d_spacing", PreviewPixels::new::<35>)
        .i18n("settings_item_texture_preview_2d_spacing_label", "settings_item_texture_preview_2d_spacing_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("2D texture preview spacing between front and back views");
    /// Seconds between mail outbox dispatch polls.
    pub const MAIL_OUTBOX_DISPATCH_INTERVAL_SECS: Bounded<Positive> = ("mail_outbox_dispatch_interval_secs", Bounded::new::<5>)
        .i18n("settings_item_mail_outbox_dispatch_interval_secs_label", "settings_item_mail_outbox_dispatch_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_MAIL)
        .described("Seconds between mail outbox dispatch polls");
    /// Default interval for project background task dispatch loops.
    pub const BACKGROUND_TASK_DISPATCH_INTERVAL_SECS: Bounded<Positive> = ("background_task_dispatch_interval_secs", Bounded::new::<5>)
        .i18n("settings_item_background_task_dispatch_interval_secs_label", "settings_item_background_task_dispatch_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Default interval for project background task dispatch loops");
    /// Maximum idle backoff interval for background task dispatch loops.
    pub const BACKGROUND_TASK_DISPATCH_IDLE_MAX_INTERVAL_SECS: Bounded<Positive> = ("background_task_dispatch_idle_max_interval_secs", Bounded::new::<60>)
        .i18n("settings_item_background_task_dispatch_idle_max_interval_secs_label", "settings_item_background_task_dispatch_idle_max_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Maximum idle backoff interval for background task dispatch loops");
    /// Maximum number of generic background tasks processed concurrently.
    pub const BACKGROUND_TASK_MAX_CONCURRENCY: Bounded<Positive> = ("background_task_max_concurrency", Bounded::new::<4>)
        .i18n("settings_item_background_task_max_concurrency_label", "settings_item_background_task_max_concurrency_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Maximum number of generic background tasks processed concurrently");
    /// Default max attempts for retryable project background tasks.
    pub const BACKGROUND_TASK_MAX_ATTEMPTS: TaskAttempts = ("background_task_max_attempts", TaskAttempts::new::<3>)
        .i18n("settings_item_background_task_max_attempts_label", "settings_item_background_task_max_attempts_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Default max attempts for retryable project background tasks");
    /// How long completed background task records and artifacts are retained.
    pub const TASK_RETENTION_HOURS: TaskRetentionHours = ("task_retention_hours", TaskRetentionHours::new::<24>)
        .i18n("settings_item_task_retention_hours_label", "settings_item_task_retention_hours_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("How long completed background task records and artifacts are retained");
    /// Maximum page size accepted by background task list APIs.
    pub const TASK_LIST_MAX_LIMIT: Bounded<Positive> = ("task_list_max_limit", Bounded::new::<100>)
        .i18n("settings_item_task_list_max_limit_label", "settings_item_task_list_max_limit_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_TASKS)
        .described("Maximum page size accepted by background task list APIs");
    /// Default interval for project maintenance cleanup loops.
    pub const MAINTENANCE_CLEANUP_INTERVAL_SECS: Bounded<Positive> = ("maintenance_cleanup_interval_secs", Bounded::new::<3600>)
        .i18n("settings_item_maintenance_cleanup_interval_secs_label", "settings_item_maintenance_cleanup_interval_secs_desc")
        .in_category(CONFIG_CATEGORY_RUNTIME_MAINTENANCE)
        .described("Default interval for project maintenance cleanup loops");
}

#[cfg(test)]
mod tests;
