//! Public site URLs: the origins of `public_site_url` and the application URLs built from them.
//!
//! The setting is Forge's [`PublicSiteOrigins`](aster_forge_utils::url::PublicSiteOrigins):
//! http(s) origins without paths or wildcards, lower-cased, in order. The request-origin choice
//! and the URL joining are Forge's too.

use crate::config::RuntimeConfig;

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

/// The configured origin matching the request's scheme and host, or the first configured
/// origin when none matches.
pub fn public_site_url_for_request(
    runtime_config: &RuntimeConfig,
    scheme: &str,
    host: &str,
) -> Option<String> {
    aster_forge_utils::url::public_site_origin_for_request(
        runtime_config.public_site_origins().as_slice(),
        scheme,
        host,
    )
}

/// Joins the first configured public origin with `path`; `None` when no
/// public origin is configured.
pub fn public_app_url(runtime_config: &RuntimeConfig, path: &str) -> Option<String> {
    let base = public_site_url(runtime_config)?;
    Some(join_origin_and_path(&base, path))
}

/// Joins the request-matched public origin with `path`; `None` when no origin
/// applies.
pub fn public_app_url_for_request(
    runtime_config: &RuntimeConfig,
    path: &str,
    scheme: &str,
    host: &str,
) -> Option<String> {
    let base = public_site_url_for_request(runtime_config, scheme, host)?;
    Some(join_origin_and_path(&base, path))
}

/// Like [`public_app_url`] but falls back to the bare (root-relative) `path`
/// when no public origin is configured, so links stay functional in-app.
pub fn public_app_url_or_path(runtime_config: &RuntimeConfig, path: &str) -> String {
    public_app_url(runtime_config, path).unwrap_or_else(|| path.to_string())
}

/// Like [`public_app_url_for_request`] but falls back to the bare
/// (root-relative) `path` when no origin matches the request.
pub fn public_app_url_or_path_for_request(
    runtime_config: &RuntimeConfig,
    path: &str,
    scheme: &str,
    host: &str,
) -> String {
    public_app_url_for_request(runtime_config, path, scheme, host)
        .unwrap_or_else(|| path.to_string())
}

/// Joins a configured origin with a root-relative path, ensuring exactly one
/// slash between the two.
pub fn join_origin_and_path(base: &str, path: &str) -> String {
    aster_forge_utils::url::join_origin_and_path(base, path)
}

#[cfg(test)]
mod tests;
