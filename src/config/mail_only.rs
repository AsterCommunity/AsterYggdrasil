//! The switches whose flows only work through mail, and the write checks that keep them off while
//! mail delivery is not configured.
//!
//! Turning such a switch on needs mail delivery configured (Forge's
//! [`MailRuntimeSettings::is_configured`]: an SMTP host and a from address), and mail delivery
//! cannot be unconfigured while one is on. Both sides refuse with the setting to change first.
//! Stored values written before the rule existed are repaired once by the upgrade migration
//! `m20261212_000001_mail_only_switches`, which uses the same rule.

use aster_forge_config::ConfigCoreError;
use aster_forge_config::system::{ConfigKey, ConfigValueLookup, SettingValue};
use aster_forge_utils::setting::Switch;

use aster_forge_mail::MailRuntimeSettings;

use crate::config::auth_runtime::{
    AUTH_EMAIL_CODE_LOGIN_ENABLED, AUTH_REGISTER_ACTIVATION_ENABLED,
};
use crate::config::definitions::Product;
use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST, build_mail_settings};
use crate::config::setting_error::{SettingValueError, SettingValueProblem};

/// The switches whose flows only work through mail: an activation link, an email sign-in code.
/// A password reset and an email change also mail, but have no switch: their entry points are
/// hidden while mail is not configured (the public `mail_configured` flag).
pub const MAIL_ONLY_SWITCHES: [&ConfigKey<Switch, Product>; 2] = [
    &AUTH_REGISTER_ACTIVATION_ENABLED,
    &AUTH_EMAIL_CODE_LOGIN_ENABLED,
];

/// The write check of `auth_register_activation_enabled`.
///
/// # Errors
/// Returns a [`ConfigCoreError`] when it is turned on while mail delivery is not configured.
pub fn check_register_activation(
    lookup: &dyn ConfigValueLookup<Product>,
    _key: &str,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    refuse_switch_without_mail(lookup, &AUTH_REGISTER_ACTIVATION_ENABLED, normalized_value)
}

/// The write check of `auth_email_code_login_enabled`.
///
/// # Errors
/// Returns a [`ConfigCoreError`] when it is turned on while mail delivery is not configured.
pub fn check_email_code_login(
    lookup: &dyn ConfigValueLookup<Product>,
    _key: &str,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    refuse_switch_without_mail(lookup, &AUTH_EMAIL_CODE_LOGIN_ENABLED, normalized_value)
}

/// The write check of `mail_smtp_host`.
///
/// # Errors
/// Returns a [`ConfigCoreError`] when the new host leaves mail delivery unconfigured while a
/// mail-only switch is on.
pub fn check_smtp_host(
    lookup: &dyn ConfigValueLookup<Product>,
    _key: &str,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    let mut settings = mail_settings(lookup)?;
    normalized_value.clone_into(&mut settings.smtp_host);
    refuse_unconfigured_mail(lookup, MAIL_SMTP_HOST.key(), &settings)
}

/// The write check of `mail_from_address`.
///
/// # Errors
/// Returns a [`ConfigCoreError`] when the new address leaves mail delivery unconfigured while a
/// mail-only switch is on.
pub fn check_from_address(
    lookup: &dyn ConfigValueLookup<Product>,
    _key: &str,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    let mut settings = mail_settings(lookup)?;
    normalized_value.clone_into(&mut settings.from_address);
    refuse_unconfigured_mail(lookup, MAIL_FROM_ADDRESS.key(), &settings)
}

fn refuse_switch_without_mail(
    lookup: &dyn ConfigValueLookup<Product>,
    switch: &ConfigKey<Switch, Product>,
    normalized_value: &str,
) -> aster_forge_config::Result<()> {
    let on = normalized_value
        .parse::<Switch>()
        .map_err(|error| ConfigCoreError::rejected_value(switch.key(), error))?
        .get();
    if on && !mail_settings(lookup)?.is_configured() {
        return Err(ConfigCoreError::rejected_value(
            switch.key(),
            SettingValueError::new(switch.key(), SettingValueProblem::NeedsMailDelivery),
        ));
    }
    Ok(())
}

fn refuse_unconfigured_mail(
    lookup: &dyn ConfigValueLookup<Product>,
    setting: &'static str,
    settings: &MailRuntimeSettings,
) -> aster_forge_config::Result<()> {
    if settings.is_configured() {
        return Ok(());
    }
    for switch in MAIL_ONLY_SWITCHES {
        if read_sibling(lookup, switch)?.get() {
            return Err(ConfigCoreError::rejected_value(
                setting,
                SettingValueError::new(
                    setting,
                    SettingValueProblem::MailOnlySwitchOn {
                        switch: switch.key(),
                    },
                ),
            ));
        }
    }
    Ok(())
}

fn mail_settings(
    lookup: &dyn ConfigValueLookup<Product>,
) -> aster_forge_config::Result<MailRuntimeSettings> {
    build_mail_settings(lookup)
        .map(|settings| settings.sender().clone())
        .map_err(|error| ConfigCoreError::rejected_value(error.key(), error))
}

fn read_sibling<T: SettingValue>(
    lookup: &dyn ConfigValueLookup<Product>,
    key: &ConfigKey<T, Product>,
) -> aster_forge_config::Result<T> {
    key.read(lookup)
        .map_err(|error| ConfigCoreError::rejected_value(key.key(), error))
}

#[cfg(test)]
mod tests;
