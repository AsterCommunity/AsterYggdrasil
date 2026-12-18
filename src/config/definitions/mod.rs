//! The runtime system settings: [`CONFIG_REGISTRY`] lists the config groups.
//!
//! Each domain module (`auth_runtime`, `yggdrasil`, `texture_preview`, ...) declares its own
//! typed keys next to the code that reads them, in one `define_config_group!`. A key carries
//! the setting's type, which is its write check and its read (`KEY.read(runtime_config.values())`),
//! its default and its metadata. This file holds the registry, the categories and the keys
//! that are no longer read.

use crate::config::{
    audit, auth_runtime, branding, cors, mail, operations, site_url, texture_library,
    texture_preview, yggdrasil,
};

mod categories;

pub use categories::*;

/// A legacy key that once named the per-instance avatar directory; a stored row is deleted by
/// the startup's default seeding.
pub const DEPRECATED_AVATAR_DIR_KEY: &str = "avatar_dir";

/// The switch that once chose `Secure` session cookies. Forge's cookie transport decides each
/// request's cookie attributes by the scheme it came in on (AsterForge#788), so it is gone.
pub const DEPRECATED_COOKIE_SECURE_KEY: &str = "auth_cookie_secure";

/// The attempts of a background task: Forge's task kinds declare their own now.
pub const DEPRECATED_TASK_MAX_ATTEMPTS_KEY: &str = "background_task_max_attempts";

/// Stored keys that are no longer read; the startup's default seeding deletes them.
// TODO(1.0): drop this list (and the per-key constants); remove when v0.1.0-beta.3 has shipped
// (the deletion runs in every release's startup seeding, so any instance that has booted a
// release since v0.1.0-alpha.6 has had its stale rows deleted; rows on an instance that skips
// straight from a pre-alpha.6 release to 1.0 would only linger unread, which is harmless).
pub const DEPRECATED_SYSTEM_CONFIG_KEYS: &[&str] = &[
    DEPRECATED_AVATAR_DIR_KEY,
    DEPRECATED_COOKIE_SECURE_KEY,
    DEPRECATED_TASK_MAX_ATTEMPTS_KEY,
];

aster_forge_config::define_config_registry! {
    /// Every runtime system setting of AsterYggdrasil.
    pub static CONFIG_REGISTRY: ConfigRegistry<Product> = [
        site_url::Site,
        branding::Branding,
        auth_runtime::Auth,
        cors::Cors,
        audit::Audit,
        mail::Mail,
        yggdrasil::Yggdrasil,
        texture_library::TextureLibrary,
        texture_preview::TexturePreview,
        operations::Operations,
    ];
}

#[cfg(test)]
mod tests;
