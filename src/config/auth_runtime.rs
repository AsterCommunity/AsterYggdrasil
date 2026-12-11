//! Authentication runtime settings: the typed keys of the [`Auth`] group and the policies the
//! auth services read, built from them.
//!
//! Token lifetimes are not part of a policy: the session code reads [`AUTH_ACCESS_TOKEN_TTL_SECS`]
//! and [`AUTH_REFRESH_TOKEN_TTL_SECS`] when it issues a token, so a change applies to the next
//! token.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use aster_forge_auth::accounts::RegistrationWindow;
use aster_forge_auth::tokens::TokenLifetime;
use aster_forge_auth::verification::{CooldownPeriod, TokenTtl};
use aster_forge_config::ConfigValueProblem;
use aster_forge_config::system::{
    ConfigKey, ConfigReadError, ConfigValueLookup, ConfigValueType, SettingValue,
    SyncConfigSnapshot, parse_single_string_enum_selection,
};
use aster_forge_utils::setting::{Bounded, Bounds, CountBounds, DurationBounds, Switch};
use aster_forge_validation::email::policy::EmailPolicyList;

use crate::config::definitions::{
    CONFIG_CATEGORY_AUTH_CAPTCHA, CONFIG_CATEGORY_AUTH_EMAIL_POLICY, CONFIG_CATEGORY_AUTH_LOGIN,
    CONFIG_CATEGORY_AUTH_RECOVERY, CONFIG_CATEGORY_AUTH_REGISTRATION, CONFIG_CATEGORY_AUTH_SESSION,
    CONFIG_REGISTRY, Product,
};

aster_forge_config::define_config_group! {
    /// The authentication settings.
    pub group Auth: ConfigGroup<Product>;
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
}

/// The CAPTCHA answer lifetime: 1 second to 1 hour.
#[derive(Debug)]
pub enum CaptchaTtlBounds {}

impl Bounds for CaptchaTtlBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 60 * 60;
    const NAME: &'static str = "captcha lifetime (seconds)";
}

impl DurationBounds for CaptchaTtlBounds {}

/// A value of [`CaptchaTtlBounds`].
pub type CaptchaTtl = Bounded<CaptchaTtlBounds>;

/// The CAPTCHA code length: 4 to 8 characters.
#[derive(Debug)]
pub enum CaptchaLengthBounds {}

impl Bounds for CaptchaLengthBounds {
    const MIN: u64 = 4;
    const MAX: u64 = 8;
    const NAME: &'static str = "captcha length (characters)";
}

impl CountBounds for CaptchaLengthBounds {}

/// A value of [`CaptchaLengthBounds`].
pub type CaptchaLength = Bounded<CaptchaLengthBounds>;

/// The answers a CAPTCHA challenge accepts: 1 to 10.
#[derive(Debug)]
pub enum CaptchaAttemptsBounds {}

impl Bounds for CaptchaAttemptsBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 10;
    const NAME: &'static str = "captcha attempts";
}

impl CountBounds for CaptchaAttemptsBounds {}

/// A value of [`CaptchaAttemptsBounds`].
pub type CaptchaAttempts = Bounded<CaptchaAttemptsBounds>;

/// Difficulty preset for CAPTCHA image rendering; maps to concrete render
/// parameters via [`CaptchaRenderPreset::render_params`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaRenderPreset {
    /// Low distortion, generous letter spacing: easiest for humans.
    Readable,
    /// Middle ground between readability and bot resistance (the default).
    Balanced,
    /// Heavy distortion, noise, and compression: hardest to solve.
    Hardened,
}

impl CaptchaRenderPreset {
    /// Every preset in canonical order, used for validation and schema docs.
    pub const ALL: [Self; 3] = [Self::Readable, Self::Balanced, Self::Hardened];

    /// Lowercase name as stored in the runtime config value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Readable => "readable",
            Self::Balanced => "balanced",
            Self::Hardened => "hardened",
        }
    }

    fn from_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|preset| preset.as_str() == value.trim())
    }

    /// Concrete image render parameters (height, noise, distortion, JPEG
    /// compression) for this preset.
    pub const fn render_params(self) -> CaptchaRenderParams {
        match self {
            Self::Readable => CaptchaRenderParams {
                height: 54,
                complexity: 1,
                compression: 86,
                interference_lines: 1,
                interference_ellipses: 0,
                distortion: 1,
            },
            Self::Balanced => CaptchaRenderParams {
                height: 58,
                complexity: 2,
                compression: 78,
                interference_lines: 2,
                interference_ellipses: 1,
                distortion: 2,
            },
            Self::Hardened => CaptchaRenderParams {
                height: 64,
                complexity: 4,
                compression: 58,
                interference_lines: 4,
                interference_ellipses: 3,
                distortion: 4,
            },
        }
    }
}

/// One of the preset names, surrounding whitespace ignored; a legacy one-item JSON array is
/// read as its item.
impl FromStr for CaptchaRenderPreset {
    type Err = ConfigValueProblem;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_single_string_enum_selection(value, "readable, balanced, hardened", Self::from_name)
    }
}

impl fmt::Display for CaptchaRenderPreset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl SettingValue for CaptchaRenderPreset {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringEnum;
}

/// Concrete CAPTCHA image render parameters selected by a preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptchaRenderParams {
    /// Captcha image height in pixels.
    pub height: u32,
    /// Text complexity level (letter style/overlap) used by the renderer.
    pub complexity: u32,
    /// JPEG compression quality (0-100); lower quality adds noise.
    pub compression: u32,
    /// Number of interference lines drawn across the image.
    pub interference_lines: u32,
    /// Number of interference ellipses drawn across the image.
    pub interference_ellipses: u32,
    /// Text distortion intensity level applied by the renderer.
    pub distortion: u32,
}

/// Core account auth switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeAuthPolicy {
    /// Whether session cookies carry the `Secure` flag.
    pub cookie_secure: bool,
    /// Whether self-registration is open.
    pub allow_user_registration: bool,
    /// Whether passkey (WebAuthn) login is available.
    pub passkey_login_enabled: bool,
    /// Whether new accounts must activate via emailed link.
    pub register_activation_enabled: bool,
}

impl RuntimeAuthPolicy {
    /// The policy the stored settings give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            cookie_secure: AUTH_COOKIE_SECURE.read(values)?.get(),
            allow_user_registration: AUTH_ALLOW_USER_REGISTRATION.read(values)?.get(),
            passkey_login_enabled: AUTH_PASSKEY_LOGIN_ENABLED.read(values)?.get(),
            register_activation_enabled: AUTH_REGISTER_ACTIVATION_ENABLED.read(values)?.get(),
        })
    }
}

/// Email verification budgets for contact-change, register activation, and
/// password reset flows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeContactVerificationPolicy {
    /// Register activation link lifetime, in seconds.
    pub register_activation_ttl_secs: u64,
    /// Contact (email) change verification link lifetime, in seconds.
    pub contact_change_ttl_secs: u64,
    /// Minimum interval between verification mail resends, in seconds.
    pub resend_cooldown_secs: u64,
    /// Password reset link lifetime, in seconds.
    pub password_reset_ttl_secs: u64,
    /// Minimum interval between password reset requests, in seconds.
    pub password_reset_request_cooldown_secs: u64,
}

impl RuntimeContactVerificationPolicy {
    /// The budgets the stored settings give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            register_activation_ttl_secs: AUTH_REGISTER_ACTIVATION_TTL_SECS.read(values)?.as_secs(),
            contact_change_ttl_secs: AUTH_CONTACT_CHANGE_TTL_SECS.read(values)?.as_secs(),
            resend_cooldown_secs: AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS
                .read(values)?
                .as_secs(),
            password_reset_ttl_secs: AUTH_PASSWORD_RESET_TTL_SECS.read(values)?.as_secs(),
            password_reset_request_cooldown_secs: AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS
                .read(values)?
                .as_secs(),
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

/// CAPTCHA challenge settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCaptchaPolicy {
    /// Whether the CAPTCHA master switch is on.
    pub enabled: bool,
    /// Whether login should require a CAPTCHA (when enabled).
    pub login_required: bool,
    /// Whether registration should require a CAPTCHA (when enabled).
    pub register_required: bool,
    /// Whether invitation acceptance should require a CAPTCHA (when enabled).
    pub invitation_accept_required: bool,
    /// Whether resending register activation mail should require a CAPTCHA
    /// (when enabled).
    pub register_activation_resend_required: bool,
    /// CAPTCHA answer lifetime, in seconds.
    pub ttl_secs: u64,
    /// Image difficulty preset.
    pub preset: CaptchaRenderPreset,
    /// CAPTCHA code length, in characters.
    pub length: u64,
    /// Verification attempts allowed per challenge.
    pub max_attempts: u64,
}

impl RuntimeCaptchaPolicy {
    /// The settings the stored values give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            enabled: AUTH_CAPTCHA_ENABLED.read(values)?.get(),
            login_required: AUTH_CAPTCHA_LOGIN_REQUIRED.read(values)?.get(),
            register_required: AUTH_CAPTCHA_REGISTER_REQUIRED.read(values)?.get(),
            invitation_accept_required: AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED.read(values)?.get(),
            register_activation_resend_required: AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED
                .read(values)?
                .get(),
            ttl_secs: AUTH_CAPTCHA_TTL_SECS.read(values)?.as_secs(),
            preset: AUTH_CAPTCHA_PRESET.read(values)?,
            length: AUTH_CAPTCHA_LENGTH.read(values)?.into(),
            max_attempts: AUTH_CAPTCHA_MAX_ATTEMPTS.read(values)?.into(),
        })
    }

    /// This policy with the values of `pending` (keys to stored text, as an admin submitted them
    /// for a preview) in place of the stored ones; a key `pending` does not name keeps its value.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a pending value that does not parse.
    pub fn with_pending(
        &self,
        pending: &BTreeMap<String, String>,
    ) -> Result<Self, ConfigReadError> {
        let lookup = CONFIG_REGISTRY.lookup(|key: &str| pending.get(key).cloned());
        Ok(Self {
            enabled: pending_or(pending, &AUTH_CAPTCHA_ENABLED, &lookup)?
                .map_or(self.enabled, Switch::get),
            login_required: pending_or(pending, &AUTH_CAPTCHA_LOGIN_REQUIRED, &lookup)?
                .map_or(self.login_required, Switch::get),
            register_required: pending_or(pending, &AUTH_CAPTCHA_REGISTER_REQUIRED, &lookup)?
                .map_or(self.register_required, Switch::get),
            invitation_accept_required: pending_or(
                pending,
                &AUTH_CAPTCHA_INVITATION_ACCEPT_REQUIRED,
                &lookup,
            )?
            .map_or(self.invitation_accept_required, Switch::get),
            register_activation_resend_required: pending_or(
                pending,
                &AUTH_CAPTCHA_REGISTER_ACTIVATION_RESEND_REQUIRED,
                &lookup,
            )?
            .map_or(self.register_activation_resend_required, Switch::get),
            ttl_secs: pending_or(pending, &AUTH_CAPTCHA_TTL_SECS, &lookup)?
                .map_or(self.ttl_secs, CaptchaTtl::as_secs),
            preset: pending_or(pending, &AUTH_CAPTCHA_PRESET, &lookup)?.unwrap_or(self.preset),
            length: pending_or(pending, &AUTH_CAPTCHA_LENGTH, &lookup)?
                .map_or(self.length, u64::from),
            max_attempts: pending_or(pending, &AUTH_CAPTCHA_MAX_ATTEMPTS, &lookup)?
                .map_or(self.max_attempts, u64::from),
        })
    }

    /// Whether login should present a CAPTCHA: requires the master switch.
    pub fn login_required(&self) -> bool {
        self.enabled && self.login_required
    }

    /// Whether registration should present a CAPTCHA: requires the master
    /// switch.
    pub fn register_required(&self) -> bool {
        self.enabled && self.register_required
    }

    /// Whether accepting a user invitation should present a CAPTCHA: requires
    /// the master switch.
    pub fn invitation_accept_required(&self) -> bool {
        self.enabled && self.invitation_accept_required
    }

    /// Whether resending register activation mail should present a CAPTCHA:
    /// requires the master switch.
    pub fn register_activation_resend_required(&self) -> bool {
        self.enabled && self.register_activation_resend_required
    }
}

/// The pending value of `key`, read from `lookup`, when `pending` names it.
fn pending_or<T: SettingValue>(
    pending: &BTreeMap<String, String>,
    key: &ConfigKey<T, Product>,
    lookup: &impl ConfigValueLookup<Product>,
) -> Result<Option<T>, ConfigReadError> {
    if pending.contains_key(key.key()) {
        key.read(lookup).map(Some)
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
