//! Public site URLs: the origins of `public_site_url` and the application URLs built from them,
//! and the avatar mirror of `gravatar_base_url`.
//!
//! The setting is Forge's
//! [`PublicSiteOrigins`](aster_forge_utils::url::PublicSiteOrigins): http(s) origins without
//! paths or wildcards, lower-cased, in order. The request-origin choice and the URL joining are
//! Forge's too.

use aster_forge_utils::avatar::GravatarBaseUrl;
use aster_forge_utils::url::PublicSiteOrigins;

use crate::config::RuntimeConfig;
use crate::config::definitions::{
    CONFIG_CATEGORY_SITE_PUBLIC, CONFIG_CATEGORY_USER_AVATAR, Product,
};

aster_forge_config::define_config_group! {
    /// The public site settings: the site's origins and the avatar mirror.
    pub group Site: ConfigGroup<Product>;
    /// Public origins used to build externally visible application URLs.
    pub const PUBLIC_SITE_URL: PublicSiteOrigins = ("public_site_url", PublicSiteOrigins::default)
        .i18n("settings_item_public_site_url_label", "settings_item_public_site_url_desc")
        .in_category(CONFIG_CATEGORY_SITE_PUBLIC)
        .described("Public origins used to build externally visible application URLs");
    /// Gravatar avatar base URL; change to a proxy or mirror if needed.
    pub const GRAVATAR_BASE_URL: GravatarBaseUrl = ("gravatar_base_url", GravatarBaseUrl::default)
        .i18n("settings_item_gravatar_base_url_label", "settings_item_gravatar_base_url_desc")
        .in_category(CONFIG_CATEGORY_USER_AVATAR)
        .described("Gravatar avatar base URL; change to a proxy or mirror if needed");
}

/// The configured public origins, in order.
pub fn public_site_urls(runtime_config: &RuntimeConfig) -> Vec<String> {
    runtime_config.public_site_origins().as_slice().to_vec()
}

/// The first configured public origin, or `None` when none is set.
pub fn public_site_url(runtime_config: &RuntimeConfig) -> Option<String> {
    runtime_config
        .public_site_origins()
        .as_slice()
        .first()
        .cloned()
}

/// Joins the first configured public origin with `path`; `None` when no
/// public origin is configured.
pub fn public_app_url(runtime_config: &RuntimeConfig, path: &str) -> Option<String> {
    let base = public_site_url(runtime_config)?;
    Some(join_origin_and_path(&base, path))
}

/// Like [`public_app_url`] but falls back to the bare (root-relative) `path`
/// when no public origin is configured, so links stay functional in-app.
pub fn public_app_url_or_path(runtime_config: &RuntimeConfig, path: &str) -> String {
    public_app_url(runtime_config, path).unwrap_or_else(|| path.to_string())
}

/// Joins a configured origin with a root-relative path, ensuring exactly one
/// slash between the two.
pub fn join_origin_and_path(base: &str, path: &str) -> String {
    aster_forge_utils::url::join_origin_and_path(base, path)
}

#[cfg(test)]
mod tests;
