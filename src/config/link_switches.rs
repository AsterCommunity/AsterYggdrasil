//! The switches whose flows mail a link, and the rule that keeps them off while no public site
//! URL is configured: a mailed link points at `public_site_url`, so without it the flow answers
//! `500 config.public_site_url_required`.
//!
//! The rule is checked only where an administrator saves a setting
//! ([`check_admin_write`](crate::config::link_switches::check_admin_write)), not as
//! a registry write check (`validated_with`, as [`super::mail_only`](crate::config::mail_only)
//! is). Startup checks every
//! stored value with the registry's write checks: a site that stored a link switch on without a
//! public site URL (allowed before the adoption, where the link fell back to a relative path)
//! would then be refused at startup, and with no command line to change a setting its
//! administrator could not repair it. Such a site starts;
//! [`log_unreachable_links`](crate::config::link_switches::log_unreachable_links) says at ERROR
//! which flows fail until `public_site_url` is set, and the settings page refuses to save the
//! combination again.

use aster_forge_config::ConfigCoreError;
use aster_forge_config::system::{ConfigKey, ConfigValueLookup};
use aster_forge_utils::setting::Switch;
use aster_forge_utils::url::PublicSiteOrigins;

use crate::config::auth_runtime::AUTH_REGISTER_ACTIVATION_ENABLED;
use crate::config::definitions::Product;
use crate::config::setting_error::{SettingValueError, SettingValueProblem};
use crate::config::site_url::PUBLIC_SITE_URL;

/// The switches whose flow mails a link: an activation link. A password reset and an email change
/// also mail a link but have no switch; their entry points are hidden while no link can go out
/// (the public `mail_links_available` flag).
pub const LINK_SWITCHES: [&ConfigKey<Switch, Product>; 1] = [&AUTH_REGISTER_ACTIVATION_ENABLED];

/// What a stored setting would become: `key` with `storage_value`, every other key as stored.
struct Write<'a> {
    current: &'a dyn ConfigValueLookup<Product>,
    key: &'a str,
    storage_value: &'a str,
}

impl Write<'_> {
    fn switch_on(&self, switch: &ConfigKey<Switch, Product>) -> aster_forge_config::Result<bool> {
        if self.key == switch.key() {
            return self
                .storage_value
                .parse::<Switch>()
                .map(Switch::get)
                .map_err(|error| ConfigCoreError::rejected_value(switch.key(), error));
        }
        Ok(switch
            .read(self.current)
            .map_err(|error| ConfigCoreError::rejected_value(switch.key(), error))?
            .get())
    }

    fn has_public_origin(&self) -> aster_forge_config::Result<bool> {
        let origins = if self.key == PUBLIC_SITE_URL.key() {
            self.storage_value
                .parse::<PublicSiteOrigins>()
                .map_err(|error| ConfigCoreError::rejected_value(PUBLIC_SITE_URL.key(), error))?
        } else {
            PUBLIC_SITE_URL
                .read(self.current)
                .map_err(|error| ConfigCoreError::rejected_value(PUBLIC_SITE_URL.key(), error))?
        };
        Ok(!origins.as_slice().is_empty())
    }
}

/// The check of an administrator's save of `key` as `storage_value` (already normalized) over the
/// `current` settings: a link switch is not turned on while `public_site_url` is empty, and
/// `public_site_url` is not cleared while a link switch is on. Any other key passes.
///
/// # Errors
///
/// A [`ConfigCoreError`] naming the refused key and the setting to change first.
pub fn check_admin_write(
    current: &dyn ConfigValueLookup<Product>,
    key: &str,
    storage_value: &str,
) -> aster_forge_config::Result<()> {
    let write = Write {
        current,
        key,
        storage_value,
    };
    let refused = |setting: &'static str, problem| {
        Err(ConfigCoreError::rejected_value(
            setting,
            SettingValueError::new(setting, problem),
        ))
    };
    if key == PUBLIC_SITE_URL.key() {
        if write.has_public_origin()? {
            return Ok(());
        }
        for switch in LINK_SWITCHES {
            if write.switch_on(switch)? {
                return refused(
                    PUBLIC_SITE_URL.key(),
                    SettingValueProblem::LinkSwitchOn {
                        switch: switch.key(),
                    },
                );
            }
        }
    } else if let Some(switch) = LINK_SWITCHES.into_iter().find(|switch| switch.key() == key)
        && write.switch_on(switch)?
        && !write.has_public_origin()?
    {
        return refused(switch.key(), SettingValueProblem::NeedsPublicSiteUrl);
    }
    Ok(())
}

/// The link switches stored on while `public_site_url` is empty: their flows answer
/// `config.public_site_url_required` until it is set. A value that does not read counts as off
/// (startup refuses it before this runs).
pub fn unreachable_link_switches(values: &dyn ConfigValueLookup<Product>) -> Vec<&'static str> {
    let has_origin = PUBLIC_SITE_URL
        .read(values)
        .is_ok_and(|origins| !origins.as_slice().is_empty());
    if has_origin {
        return Vec::new();
    }
    LINK_SWITCHES
        .iter()
        .filter(|switch| switch.read(values).is_ok_and(|value| value.get()))
        .map(|switch| switch.key())
        .collect()
}

/// Logs at ERROR each link switch stored on without a public site URL, with the flows that fail
/// and the setting to configure. The site starts anyway (see the module).
pub fn log_unreachable_links(values: &dyn ConfigValueLookup<Product>) {
    for switch in unreachable_link_switches(values) {
        tracing::error!(
            setting = switch,
            missing = PUBLIC_SITE_URL.key(),
            "{switch} is on but public_site_url is not configured: registration activation, \
             password reset and email change links cannot be mailed and answer \
             config.public_site_url_required until public_site_url is set"
        );
    }
}

#[cfg(test)]
mod tests;
