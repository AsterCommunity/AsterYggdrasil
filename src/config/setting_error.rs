//! The refusal of a value of one of AsterYggdrasil's own runtime setting types.
//!
//! Forge's setting types refuse with their own errors (`SettingError`, `ValidationError`,
//! `MailConfigError`, ...). The product's types (origin lists, skin domains, signing keys, ...)
//! refuse with [`SettingValueError`](crate::config::setting_error::SettingValueError), which
//! names the setting and the rule and never the value:
//! it is the source of a `ConfigReadError` or a `ConfigCoreError`, both of which reach logs.

use aster_forge_config::ConfigValueProblem;

/// A value one of the product's setting types refused: the setting and the rule it broke.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{setting} {problem}")]
pub struct SettingValueError {
    setting: &'static str,
    problem: SettingValueProblem,
}

impl SettingValueError {
    /// A refusal of a value of `setting`.
    pub(crate) const fn new(setting: &'static str, problem: SettingValueProblem) -> Self {
        Self { setting, problem }
    }

    /// The refused setting's name.
    #[must_use]
    pub const fn setting(&self) -> &'static str {
        self.setting
    }

    /// The rule the value broke.
    #[must_use]
    pub const fn problem(&self) -> &SettingValueProblem {
        &self.problem
    }
}

/// The rule a refused value broke. Positions count from 0 and never quote the entry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingValueProblem {
    /// The stored shape is wrong (not a JSON array of strings, not one of the allowed names).
    #[error("{0}")]
    Shape(ConfigValueProblem),
    /// A list entry is empty.
    #[error("must not have an empty entry (entry {index})")]
    EmptyEntry {
        /// The entry's position.
        index: usize,
    },
    /// A skin domain entry is a URL, has a port or a wildcard, or has an invalid host label.
    #[error("entry {index} must be a host rule such as example.com or .example.com")]
    InvalidHostRule {
        /// The entry's position.
        index: usize,
    },
    /// A base URL list entry is not an http(s) URL without query and fragment.
    #[error("entry {index} must be an http(s) base URL without query or fragment")]
    InvalidBaseUrlEntry {
        /// The entry's position.
        index: usize,
    },
    /// The value is not an http(s) URL without query and fragment.
    #[error("must be an http(s) base URL without query or fragment")]
    InvalidBaseUrl,
    /// A CORS origin entry is not an http(s) origin.
    #[error("entry {index} must be an http(s) origin or '*'")]
    InvalidOrigin {
        /// The entry's position.
        index: usize,
    },
    /// `*` and explicit origins in one list.
    #[error("cannot mix '*' with explicit origins")]
    WildcardWithOrigins,
    /// Credentials allowed with every origin (`*`).
    #[error("cannot allow credentials while every origin ('*') is allowed")]
    CredentialsWithWildcard,
    /// Not an RSA public key in PEM (SPKI or PKCS#1).
    #[error("must be an RSA public key PEM (SPKI or PKCS#1)")]
    NotRsaPublicKey,
    /// Not a preview background spelling.
    #[error("must be transparent, none, white, black, #RRGGBB or #RRGGBBAA")]
    NotABackground,
    /// A switch whose flow sends mail, turned on while mail delivery is not configured.
    #[error(
        "cannot be turned on while mail delivery is not configured: set mail_smtp_host and \
         mail_from_address first"
    )]
    NeedsMailDelivery,
    /// Mail delivery left unconfigured while a switch whose flow sends mail is on.
    #[error(
        "cannot leave mail delivery unconfigured while {switch} is on: turn {switch} off first"
    )]
    MailOnlySwitchOn {
        /// The switch that is on.
        switch: &'static str,
    },
    /// A switch whose flow mails a link, turned on while no public site URL is configured.
    #[error(
        "cannot be turned on while public_site_url is not configured: a mailed link points at \
         it; set public_site_url first"
    )]
    NeedsPublicSiteUrl,
    /// The public site URL cleared while a switch whose flow mails a link is on.
    #[error(
        "cannot be cleared while {switch} is on: its mailed link points at it; turn {switch} \
         off first"
    )]
    LinkSwitchOn {
        /// The switch that is on.
        switch: &'static str,
    },
    /// A direct object-storage texture base URL is set: direct links bypass the server, so a
    /// withdrawn texture would stay reachable and the setting is not supported.
    #[error(
        "direct texture object links are not supported: a public object-storage base URL \
         bypasses the server and breaks texture withdrawal semantics; delete the stored value \
         so textures are served from the Yggdrasil API routes"
    )]
    UnsupportedDirectTextureLinks,
}
