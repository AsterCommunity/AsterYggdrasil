//! The email policy for local accounts: the allowlist and the blocklist.

use aster_forge_config::system::{ConfigReadError, SyncConfigSnapshot};
use aster_forge_validation::email::policy::{EmailPolicyList, normalized_email_and_domain};

use crate::api::error_code::AsterErrorCode;
use crate::config::auth_runtime::{AUTH_LOCAL_EMAIL_ALLOWLIST, AUTH_LOCAL_EMAIL_BLOCKLIST};
use crate::config::definitions::Product;
use crate::errors::{AsterError, Result};

/// Runtime email policy for local accounts, combining the
/// `auth_local_email_allowlist` and `auth_local_email_blocklist` arrays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEmailPolicy {
    /// Allowed emails/domains; empty means "no allowlist restriction".
    allowlist: EmailPolicyList,
    /// Blocked emails/domains, checked before the allowlist.
    blocklist: EmailPolicyList,
}

impl LocalEmailPolicy {
    /// The policy the stored lists give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored list that does not parse; it names the key
    /// and the rule, never an entry.
    pub fn build(
        values: &SyncConfigSnapshot<Product>,
    ) -> std::result::Result<Self, ConfigReadError> {
        Ok(Self {
            allowlist: AUTH_LOCAL_EMAIL_ALLOWLIST.read(values)?,
            blocklist: AUTH_LOCAL_EMAIL_BLOCKLIST.read(values)?,
        })
    }

    /// Checks `email` against the blocklist and then the allowlist, as applied
    /// to local account sign-up/login. An empty allowlist permits everything
    /// not blocked.
    pub fn check(&self, email: &str) -> Result<()> {
        let (normalized, domain) = normalized_email_and_domain(email)?;

        if self.blocklist.matches(&normalized, &domain) {
            return Err(email_blocked_error());
        }

        if !self.allowlist.is_empty() && !self.allowlist.matches(&normalized, &domain) {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::AuthEmailNotAllowlisted,
                "email address is not allowed by local account policy",
            ));
        }

        Ok(())
    }
}

fn email_blocked_error() -> AsterError {
    AsterError::validation_error_code(
        AsterErrorCode::AuthEmailBlocked,
        "email address is blocked by local account policy",
    )
}

#[cfg(test)]
mod tests;
