//! The categories a system setting belongs to.

/// Settings category for publicly visible site origins.
pub const CONFIG_CATEGORY_SITE_PUBLIC: &str = "site.public";
/// Settings category for branding (title, description, favicon, wordmarks).
pub const CONFIG_CATEGORY_SITE_BRANDING: &str = "site.branding";
/// Settings category for session/cookie and token lifetime controls.
pub const CONFIG_CATEGORY_AUTH_SESSION: &str = "auth.session";
/// Settings category for registration and activation controls.
pub const CONFIG_CATEGORY_AUTH_REGISTRATION: &str = "auth.registration";
/// Settings category for password reset and account recovery controls.
pub const CONFIG_CATEGORY_AUTH_RECOVERY: &str = "auth.recovery";
/// Settings category for login method switches (email code, passkey).
pub const CONFIG_CATEGORY_AUTH_LOGIN: &str = "auth.login";
/// Settings category for CAPTCHA challenge controls.
pub const CONFIG_CATEGORY_AUTH_CAPTCHA: &str = "auth.captcha";
/// Settings category for email allow/block policy lists.
pub const CONFIG_CATEGORY_AUTH_EMAIL_POLICY: &str = "auth.email_policy";
/// Settings category for avatar (Gravatar) configuration.
pub const CONFIG_CATEGORY_USER_AVATAR: &str = "user.avatar";
/// Settings category for CORS policy controls.
pub const CONFIG_CATEGORY_NETWORK_CORS: &str = "network.cors";
/// Settings category for audit log switches and scope.
pub const CONFIG_CATEGORY_AUDIT_LOG: &str = "audit.log";
/// Settings category for background task execution tuning.
pub const CONFIG_CATEGORY_RUNTIME_TASKS: &str = "runtime.tasks";
/// Settings category for mail outbox dispatch tuning.
pub const CONFIG_CATEGORY_RUNTIME_MAIL: &str = "runtime.mail";
/// Settings category for periodic maintenance sweep tuning.
pub const CONFIG_CATEGORY_RUNTIME_MAINTENANCE: &str = "runtime.maintenance";
/// Settings category for SMTP connection settings.
pub const CONFIG_CATEGORY_MAIL_CONFIG: &str = "mail.config";
/// Settings category for editable mail template overrides.
pub const CONFIG_CATEGORY_MAIL_TEMPLATE: &str = "mail.template";
/// Settings category for authlib-injector metadata controls.
pub const CONFIG_CATEGORY_YGGDRASIL_METADATA: &str = "yggdrasil.metadata";
/// Settings category for Yggdrasil token/login controls.
pub const CONFIG_CATEGORY_YGGDRASIL_AUTH: &str = "yggdrasil.auth";
/// Settings category for texture upload limits and whitelists.
pub const CONFIG_CATEGORY_YGGDRASIL_TEXTURES: &str = "yggdrasil.textures";
/// Settings category for texture signature key material.
pub const CONFIG_CATEGORY_YGGDRASIL_SIGNING: &str = "yggdrasil.signing";
/// Settings category for public texture library policy.
pub const CONFIG_CATEGORY_TEXTURE_LIBRARY: &str = "texture.library";
/// Settings category for server-side texture preview rendering controls.
pub const CONFIG_CATEGORY_TEXTURE_PREVIEW: &str = "texture.preview";

/// Categories a `system_config` row may declare; guards against typos when
/// operators add custom rows.
pub const SYSTEM_CONFIG_ALLOWED_CATEGORIES: &[&str] = &[
    CONFIG_CATEGORY_SITE_PUBLIC,
    CONFIG_CATEGORY_SITE_BRANDING,
    CONFIG_CATEGORY_AUTH_SESSION,
    CONFIG_CATEGORY_AUTH_REGISTRATION,
    CONFIG_CATEGORY_AUTH_RECOVERY,
    CONFIG_CATEGORY_AUTH_LOGIN,
    CONFIG_CATEGORY_AUTH_CAPTCHA,
    CONFIG_CATEGORY_AUTH_EMAIL_POLICY,
    CONFIG_CATEGORY_USER_AVATAR,
    CONFIG_CATEGORY_NETWORK_CORS,
    CONFIG_CATEGORY_AUDIT_LOG,
    CONFIG_CATEGORY_RUNTIME_TASKS,
    CONFIG_CATEGORY_RUNTIME_MAIL,
    CONFIG_CATEGORY_RUNTIME_MAINTENANCE,
    CONFIG_CATEGORY_MAIL_CONFIG,
    CONFIG_CATEGORY_MAIL_TEMPLATE,
    CONFIG_CATEGORY_YGGDRASIL_METADATA,
    CONFIG_CATEGORY_YGGDRASIL_AUTH,
    CONFIG_CATEGORY_YGGDRASIL_TEXTURES,
    CONFIG_CATEGORY_YGGDRASIL_SIGNING,
    CONFIG_CATEGORY_TEXTURE_LIBRARY,
    CONFIG_CATEGORY_TEXTURE_PREVIEW,
];
