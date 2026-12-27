//! Authentication runtime settings: the typed keys of the `Auth` group and the policies the
//! auth services read, built from them.
//!
//! Token lifetimes are not part of a policy: the session code reads `AUTH_ACCESS_TOKEN_TTL_SECS`
//! and `AUTH_REFRESH_TOKEN_TTL_SECS` when it issues a token, so a change applies to the next
//! token.

use std::collections::BTreeMap;

use aster_forge_auth::captcha::{CaptchaMaxAttempts, CaptchaPolicy, CaptchaTtl};
use aster_forge_auth::flows::RegistrationWindow;
use aster_forge_auth::tokens::TokenLifetime;
use aster_forge_auth::verification::{CooldownPeriod, TokenTtl};
use aster_forge_cache::GcraFallback;
use aster_forge_captcha::{CaptchaLength, CaptchaRenderPreset, ImageOptions};
use aster_forge_config::system::{
    ConfigKey, ConfigReadError, ConfigValueLookup, SettingValue, SyncConfigSnapshot,
};
use aster_forge_utils::setting::Switch;
use aster_forge_validation::email::policy::EmailPolicyList;

use crate::config::definitions::{
    CONFIG_CATEGORY_AUTH_CAPTCHA, CONFIG_CATEGORY_AUTH_EMAIL_POLICY, CONFIG_CATEGORY_AUTH_LOGIN,
    CONFIG_CATEGORY_AUTH_RECOVERY, CONFIG_CATEGORY_AUTH_REGISTRATION, CONFIG_CATEGORY_AUTH_SESSION,
    CONFIG_REGISTRY, Product,
};

aster_forge_config::define_config_group! {
    /// The authentication settings.
    pub group Auth: ConfigGroup<Product>;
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
        .described("Require activation before newly registered users can sign in")
        .validated_with(crate::config::mail_only::check_register_activation);
    /// How long a registration waits for its activation, in seconds (10 minutes to 30 days).
    /// The flows' policy carries it, so a change applies to the next registration.
    pub const AUTH_REGISTER_ACTIVATION_TTL_SECS: RegistrationWindow = ("auth_register_activation_ttl_secs", RegistrationWindow::secs::<86_400>)
        .i18n("settings_item_auth_register_activation_ttl_secs_label", "settings_item_auth_register_activation_ttl_secs_desc")
        .in_category(CONFIG_CATEGORY_AUTH_REGISTRATION)
        .described("How long a registration waits for its activation, in seconds (600 to 2592000)");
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
        .described("Enable email code login when mail plumbing is provided by the project")
        .validated_with(crate::config::mail_only::check_email_code_login);
    /// Enable passkey login when passkey plumbing is provided by the project.
    pub const AUTH_PASSKEY_LOGIN_ENABLED: Switch = ("auth_passkey_login_enabled", || Switch::from(true))
        .i18n("settings_item_auth_passkey_login_enabled_label", "settings_item_auth_passkey_login_enabled_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Enable passkey login when passkey plumbing is provided by the project");
    /// Require an account an external provider creates to set a password at its first sign-in.
    pub const AUTH_EXTERNAL_FIRST_PASSWORD_REQUIRED: Switch = ("auth_external_first_password_required", || Switch::from(true))
        .i18n("settings_item_auth_external_first_password_required_label", "settings_item_auth_external_first_password_required_desc")
        .in_category(CONFIG_CATEGORY_AUTH_LOGIN)
        .described("Require an external sign-in account to set a password at its first sign-in");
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
    pub const AUTH_CAPTCHA_MAX_ATTEMPTS: CaptchaMaxAttempts = ("auth_captcha_max_attempts", CaptchaMaxAttempts::new::<3>)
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
}

/// Core account auth switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeAuthPolicy {
    /// Whether self-registration is open.
    pub allow_user_registration: bool,
    /// Whether passkey (WebAuthn) login is available.
    pub passkey_login_enabled: bool,
    /// Whether new accounts must activate via emailed link.
    pub register_activation_enabled: bool,
    /// Whether an account an external provider creates must set a password at its first sign-in.
    pub external_first_password_required: bool,
}

impl RuntimeAuthPolicy {
    /// The policy the stored settings give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            allow_user_registration: AUTH_ALLOW_USER_REGISTRATION.read(values)?.get(),
            passkey_login_enabled: AUTH_PASSKEY_LOGIN_ENABLED.read(values)?.get(),
            register_activation_enabled: AUTH_REGISTER_ACTIVATION_ENABLED.read(values)?.get(),
            external_first_password_required: AUTH_EXTERNAL_FIRST_PASSWORD_REQUIRED
                .read(values)?
                .get(),
        })
    }
}

/// Email-code login settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeEmailCodeLoginPolicy {
    /// Whether email-code login is available at all.
    pub enabled: bool,
    /// Whether users with TOTP may fall back to a TOTP code when email
    /// delivery is unavailable.
    pub allow_totp_fallback: bool,
    /// Login code lifetime, in seconds.
    pub ttl_secs: u64,
    /// Minimum interval between code resends, in seconds.
    pub resend_cooldown_secs: u64,
}

impl RuntimeEmailCodeLoginPolicy {
    /// The settings the stored values give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            enabled: AUTH_EMAIL_CODE_LOGIN_ENABLED.read(values)?.get(),
            allow_totp_fallback: AUTH_EMAIL_CODE_LOGIN_ALLOW_TOTP_FALLBACK
                .read(values)?
                .get(),
            ttl_secs: AUTH_EMAIL_CODE_LOGIN_TTL_SECS.read(values)?.as_secs(),
            resend_cooldown_secs: AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS
                .read(values)?
                .as_secs(),
        })
    }
}

/// The captcha attempt budget's behavior while the shared cache is unavailable: this product's
/// availability decision, the same fallback every Yggdrasil rate limit takes — an in-flight
/// challenge keeps counting on the instance's own bucket, so a cache outage never fails a login.
const CAPTCHA_GCRA_FALLBACK: GcraFallback = GcraFallback::Local;

/// The CAPTCHA policy the stored settings give: Forge's kernel policy with the image options
/// the preset and length keys name.
///
/// # Errors
/// Returns the [`ConfigReadError`] of a stored value that does not parse.
pub fn captcha_policy(
    values: &(impl ConfigValueLookup<Product> + ?Sized),
) -> Result<CaptchaPolicy, ConfigReadError> {
    captcha_policy_with_pending(values, &BTreeMap::new())
}

/// [`captcha_policy`] with the values of `pending` (keys to stored text, as an administrator
/// submitted them for a preview) in place of the stored ones; a key `pending` does not name
/// keeps its value.
///
/// # Errors
/// Returns the [`ConfigReadError`] of a pending value that does not parse.
pub fn captcha_policy_with_pending(
    values: &(impl ConfigValueLookup<Product> + ?Sized),
    pending: &BTreeMap<String, String>,
) -> Result<CaptchaPolicy, ConfigReadError> {
    let lookup = CONFIG_REGISTRY.lookup(|key: &str| pending.get(key).cloned());
    Ok(CaptchaPolicy {
        enabled: pending_or_else(pending, &AUTH_CAPTCHA_ENABLED, &lookup, values)?.get(),
        login_required: pending_or_else(pending, &AUTH_CAPTCHA_LOGIN_REQUIRED, &lookup, values)?
            .get(),
        register_required: pending_or_else(
            pending,
            &AUTH_CAPTCHA_REGISTER_REQUIRED,
            &lookup,
            values,
        )?
        .get(),
        invitation_accept_required: pending_or_else(
            pending,
            &AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED,
            &lookup,
            values,
        )?
        .get(),
        register_activation_resend_required: pending_or_else(
            pending,
            &AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED,
            &lookup,
            values,
        )?
        .get(),
        ttl: pending_or_else(pending, &AUTH_CAPTCHA_TTL_SECS, &lookup, values)?,
        max_attempts: pending_or_else(pending, &AUTH_CAPTCHA_MAX_ATTEMPTS, &lookup, values)?,
        image: ImageOptions {
            preset: pending_or_else(pending, &AUTH_CAPTCHA_PRESET, &lookup, values)?,
            length: pending_or_else(pending, &AUTH_CAPTCHA_LENGTH, &lookup, values)?,
        },
        fallback: CAPTCHA_GCRA_FALLBACK,
    })
}

/// The value of `key`: the pending one when `pending` names it, else the stored one.
fn pending_or_else<T: SettingValue>(
    pending: &BTreeMap<String, String>,
    key: &ConfigKey<T, Product>,
    lookup: &(impl ConfigValueLookup<Product> + ?Sized),
    values: &(impl ConfigValueLookup<Product> + ?Sized),
) -> Result<T, ConfigReadError> {
    if pending.contains_key(key.key()) {
        key.read(lookup)
    } else {
        key.read(values)
    }
}

#[cfg(test)]
mod tests;
