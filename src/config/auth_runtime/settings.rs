//! The bounded auth settings: durations stored in `system_config` that Forge's
//! auth APIs take as checked types ([`aster_forge_auth::Bounded`]).
//!
//! A value outside its range is refused when it is saved. One already stored
//! (by an earlier release, or written to the table directly) refuses startup
//! and names the key; a running instance that loads one keeps its last valid
//! value and logs a warning. No value silently becomes the default.

use aster_forge_auth::verification::{CooldownPeriod, TokenTtl};
use aster_forge_auth::{Bounded, BoundedSetting, SettingError, TokenLifetimes};
use aster_forge_config::SystemConfigEntry;

use super::{
    AUTH_ACCESS_TOKEN_TTL_SECS_KEY, AUTH_CONTACT_CHANGE_TTL_SECS_KEY,
    AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS_KEY,
    AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS_KEY, AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY,
    AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY, AUTH_PASSWORD_RESET_TTL_SECS_KEY,
    AUTH_REFRESH_TOKEN_TTL_SECS_KEY, AUTH_REGISTER_ACTIVATION_TTL_SECS_KEY,
    AUTH_USER_INVITATION_TTL_SECS_KEY, DEFAULT_AUTH_ACCESS_TOKEN_TTL,
    DEFAULT_AUTH_CONTACT_CHANGE_TTL_SECS, DEFAULT_AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS,
    DEFAULT_AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS, DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS,
    DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS, DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS,
    DEFAULT_AUTH_REFRESH_TOKEN_TTL, DEFAULT_AUTH_REGISTER_ACTIVATION_TTL_SECS,
    DEFAULT_AUTH_USER_INVITATION_TTL_SECS,
};
use crate::errors::{AsterError, Result};

/// The bounded auth settings in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthSettings {
    /// Access and refresh token lifetimes of the site session.
    pub token_lifetimes: TokenLifetimes,
    /// Register activation link lifetime.
    pub register_activation_ttl: TokenTtl,
    /// Contact (email) change verification link lifetime.
    pub contact_change_ttl: TokenTtl,
    /// Password reset link lifetime.
    pub password_reset_ttl: TokenTtl,
    /// Invitation acceptance link lifetime.
    pub user_invitation_ttl: TokenTtl,
    /// Email login code lifetime.
    pub email_code_login_ttl: TokenTtl,
    /// Minimum interval between verification mail resends.
    pub contact_verification_resend_cooldown: CooldownPeriod,
    /// Minimum interval between password reset requests.
    pub password_reset_request_cooldown: CooldownPeriod,
    /// Minimum interval between email login code resends.
    pub email_code_login_resend_cooldown: CooldownPeriod,
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self {
            token_lifetimes: TokenLifetimes {
                access: DEFAULT_AUTH_ACCESS_TOKEN_TTL,
                refresh: DEFAULT_AUTH_REFRESH_TOKEN_TTL,
            },
            register_activation_ttl: TokenTtl::secs::<DEFAULT_AUTH_REGISTER_ACTIVATION_TTL_SECS>(),
            contact_change_ttl: TokenTtl::secs::<DEFAULT_AUTH_CONTACT_CHANGE_TTL_SECS>(),
            password_reset_ttl: TokenTtl::secs::<DEFAULT_AUTH_PASSWORD_RESET_TTL_SECS>(),
            user_invitation_ttl: TokenTtl::secs::<DEFAULT_AUTH_USER_INVITATION_TTL_SECS>(),
            email_code_login_ttl: TokenTtl::secs::<DEFAULT_AUTH_EMAIL_CODE_LOGIN_TTL_SECS>(),
            contact_verification_resend_cooldown: CooldownPeriod::secs::<
                DEFAULT_AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS,
            >(),
            password_reset_request_cooldown: CooldownPeriod::secs::<
                DEFAULT_AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS,
            >(),
            email_code_login_resend_cooldown: CooldownPeriod::secs::<
                DEFAULT_AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS,
            >(),
        }
    }
}

/// One bounded setting: its key, and how its stored value, or its absence
/// (the default), sets the field.
struct BoundedKey {
    key: &'static str,
    set: fn(&mut AuthSettings, Option<&str>) -> std::result::Result<(), SettingError>,
}

/// Every bounded setting. A new one is a field above and a line here.
const BOUNDED_KEYS: [BoundedKey; 10] = [
    BoundedKey {
        key: AUTH_ACCESS_TOKEN_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.token_lifetimes.access,
                stored,
                DEFAULT_AUTH_ACCESS_TOKEN_TTL,
            )
        },
    },
    BoundedKey {
        key: AUTH_REFRESH_TOKEN_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.token_lifetimes.refresh,
                stored,
                DEFAULT_AUTH_REFRESH_TOKEN_TTL,
            )
        },
    },
    BoundedKey {
        key: AUTH_REGISTER_ACTIVATION_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.register_activation_ttl,
                stored,
                AuthSettings::default().register_activation_ttl,
            )
        },
    },
    BoundedKey {
        key: AUTH_CONTACT_CHANGE_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.contact_change_ttl,
                stored,
                AuthSettings::default().contact_change_ttl,
            )
        },
    },
    BoundedKey {
        key: AUTH_PASSWORD_RESET_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.password_reset_ttl,
                stored,
                AuthSettings::default().password_reset_ttl,
            )
        },
    },
    BoundedKey {
        key: AUTH_USER_INVITATION_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.user_invitation_ttl,
                stored,
                AuthSettings::default().user_invitation_ttl,
            )
        },
    },
    BoundedKey {
        key: AUTH_EMAIL_CODE_LOGIN_TTL_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.email_code_login_ttl,
                stored,
                AuthSettings::default().email_code_login_ttl,
            )
        },
    },
    BoundedKey {
        key: AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.contact_verification_resend_cooldown,
                stored,
                AuthSettings::default().contact_verification_resend_cooldown,
            )
        },
    },
    BoundedKey {
        key: AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.password_reset_request_cooldown,
                stored,
                AuthSettings::default().password_reset_request_cooldown,
            )
        },
    },
    BoundedKey {
        key: AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS_KEY,
        set: |settings, stored| {
            set(
                &mut settings.email_code_login_resend_cooldown,
                stored,
                AuthSettings::default().email_code_login_resend_cooldown,
            )
        },
    },
];

fn set<S: BoundedSetting>(
    field: &mut Bounded<S>,
    stored: Option<&str>,
    default: Bounded<S>,
) -> std::result::Result<(), SettingError> {
    *field = match stored {
        Some(value) => value.parse()?,
        None => default,
    };
    Ok(())
}

impl AuthSettings {
    /// The settings stored in `configs`, for a starting instance.
    ///
    /// # Errors
    /// A configuration error naming every key whose stored value is outside
    /// its range, with the range; never the stored value.
    pub fn from_stored(configs: &[SystemConfigEntry]) -> Result<Self> {
        let mut settings = Self::default();
        let invalid = BOUNDED_KEYS
            .iter()
            .filter_map(|bounded| {
                let stored = configs
                    .iter()
                    .find(|config| config.key == bounded.key)
                    .map(|config| config.value.as_str());
                (bounded.set)(&mut settings, stored)
                    .err()
                    .map(|error| format!("`{}`: {error}", bounded.key))
            })
            .collect::<Vec<_>>();
        if invalid.is_empty() {
            return Ok(settings);
        }
        Err(AsterError::config_error(format!(
            "a stored auth setting is outside its range; set a valid value in the \
             `aster_forge_system_config` table, then start again: {}",
            invalid.join("; ")
        )))
    }

    /// Takes over the keys `changed` names, reading each stored value with
    /// `stored`. An invalid value keeps the last valid one and is logged; the
    /// next start refuses it.
    pub fn update(
        &mut self,
        changed: impl Fn(&str) -> bool,
        stored: impl Fn(&str) -> Option<String>,
    ) {
        for bounded in BOUNDED_KEYS.iter().filter(|bounded| changed(bounded.key)) {
            let mut next = *self;
            match (bounded.set)(&mut next, stored(bounded.key).as_deref()) {
                Ok(()) => *self = next,
                Err(error) => tracing::warn!(
                    key = bounded.key,
                    %error,
                    "invalid stored auth setting; the last valid value stays in use, and the \
                     next start is refused until it is fixed"
                ),
            }
        }
    }
}

/// Validates a bounded setting when it is saved and stores it as a plain
/// number. The error names the key and the range, never the value.
///
/// # Errors
/// A validation error for a value outside the setting's range.
pub fn normalize_bounded<S: BoundedSetting>(key: &str, value: &str) -> Result<String> {
    value
        .parse::<Bounded<S>>()
        .map(|parsed| parsed.to_string())
        .map_err(|error| AsterError::validation_error(format!("{key}: {error}")))
}
