//! The account flows' policy ([`FlowPolicy`]), built from Yggdrasil's runtime settings: the
//! username rules, the link lifetimes and how often each mail may go.
//!
//! Startup builds it once for `AccountFlows::new`; every configuration reload builds it again and
//! hands it to `AccountFlows::set_policy`, so a changed lifetime or cooldown applies to the next
//! request. A stored value that does not parse refuses the startup with its key; after a reload
//! the flows keep the policy in force instead (`AccountKernel::refresh_flow_policy`).

use aster_forge_auth::accounts::RegistrationWindow;
use aster_forge_auth::flows::{EmailCodePolicy, FlowPolicy, MailPolicy, PasswordSignIn};
use aster_forge_auth::verification::{
    Allowance, CodeAttempts, CodeDigits, CodePolicy, CooldownPeriod, Lifetime, TokenTtl,
};
use aster_forge_config::system::{ConfigReadError, ConfigValueLookup};

use crate::config::RuntimeValues;
use crate::config::auth_runtime::{
    AUTH_CONTACT_CHANGE_TTL_SECS, AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS,
    AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS, AUTH_EMAIL_CODE_LOGIN_TTL_SECS,
    AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS, AUTH_PASSWORD_RESET_TTL_SECS,
    AUTH_REGISTER_ACTIVATION_TTL_SECS,
};
use crate::config::definitions::Product;
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::USERNAME_POLICY;

/// An activation link lives as long as the registration window (Forge ends it with the window
/// anyway). Every window (10 minutes to 30 days) is a link lifetime (1 second to 30 days).
fn activation_lifetime(window: RegistrationWindow) -> Lifetime {
    Lifetime::new(TokenTtl::try_from(window.as_secs()).unwrap_or(TokenTtl::secs::<2_592_000>()))
}

/// How often the owner of a taken address hears that someone tried to register with it: one
/// notice an hour, whatever the number of attempts.
const ADDRESS_TAKEN_NOTICE_PERIOD: CooldownPeriod = CooldownPeriod::secs::<3_600>();

/// Email codes are not a second factor in Yggdrasil yet (`email_code_factor_in` answers `false`):
/// their shape is Forge's usual one, six digits and five attempts.
const EMAIL_CODE_DIGITS: CodeDigits = CodeDigits::new::<6>();
const EMAIL_CODE_ATTEMPTS: CodeAttempts = CodeAttempts::new::<5>();

/// The flows' policy the stored settings give.
///
/// - A password reset link lives `auth_password_reset_ttl_secs`; one is mailed (new or again)
///   per `auth_password_reset_request_cooldown_secs`.
/// - An activation link lives `auth_register_activation_ttl_secs` (never past the registration
///   window); one is mailed per `auth_contact_verification_resend_cooldown_secs`.
/// - An email change's link lives `auth_contact_change_ttl_secs`, under the same resend cooldown.
///
/// The settings are read from the runtime cache with their typed keys. A reload that lands
/// between two reads is followed by its own refresh, which reads every setting again.
///
/// # Errors
///
/// A configuration error naming the stored value that does not parse.
pub fn flow_policy(values: &RuntimeValues) -> Result<FlowPolicy> {
    flow_policy_read(values).map_err(|error| AsterError::config_error(error.to_string()))
}

fn flow_policy_read(
    values: &dyn ConfigValueLookup<Product>,
) -> std::result::Result<FlowPolicy, ConfigReadError> {
    let resend = Allowance::one_per(AUTH_CONTACT_VERIFICATION_RESEND_COOLDOWN_SECS.read(values)?);
    let reset = Allowance::one_per(AUTH_PASSWORD_RESET_REQUEST_COOLDOWN_SECS.read(values)?);
    Ok(FlowPolicy::new(
        USERNAME_POLICY,
        PasswordSignIn::Enabled,
        MailPolicy::new(
            Lifetime::new(AUTH_PASSWORD_RESET_TTL_SECS.read(values)?),
            reset.clone(),
            reset,
        ),
        MailPolicy::new(
            activation_lifetime(AUTH_REGISTER_ACTIVATION_TTL_SECS.read(values)?),
            resend.clone(),
            resend.clone(),
        ),
        MailPolicy::new(
            Lifetime::new(AUTH_CONTACT_CHANGE_TTL_SECS.read(values)?),
            resend.clone(),
            resend,
        ),
        EmailCodePolicy::new(
            CodePolicy::new(
                EMAIL_CODE_DIGITS,
                EMAIL_CODE_ATTEMPTS,
                Lifetime::new(AUTH_EMAIL_CODE_LOGIN_TTL_SECS.read(values)?),
            ),
            Allowance::one_per(AUTH_EMAIL_CODE_LOGIN_RESEND_COOLDOWN_SECS.read(values)?),
        ),
        Allowance::one_per(ADDRESS_TAKEN_NOTICE_PERIOD),
    ))
}

#[cfg(test)]
mod tests;
