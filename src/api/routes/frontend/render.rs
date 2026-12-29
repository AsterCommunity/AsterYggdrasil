//! Frontend response rendering: runtime HTML templates, cache-control and
//! content-type classification, and the small response constructors the
//! serving paths share.

use super::FRONTEND_CSP_META;
use crate::config::yggdrasil::DEFAULT_YGGDRASIL_API_ROOT_ALI;
use crate::runtime::AppState;
use actix_web::{HttpResponse, http::header};
use aster_forge_utils::html::escape_html;

const FILE_NOT_FOUND_MESSAGE: &str = "File not found";
const HTML_CACHE_CONTROL: &str = "no-cache";
pub(super) const IMMUTABLE_ASSET_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
pub(super) const STATIC_ASSET_CACHE_CONTROL: &str = "public, max-age=86400";
const PWA_CACHE_CONTROL: &str = "no-cache";
const ALI_HEADER: &str = "X-Authlib-Injector-API-Location";

pub(super) fn render_template(html: &str, state: &AppState) -> String {
    let runtime_config = state.runtime_config();
    let rendered = html
        .replace("%ASTERYGGDRASIL_VERSION%", env!("CARGO_PKG_VERSION"))
        .replace(
            "%ASTERYGGDRASIL_TITLE%",
            &escape_html(runtime_config.branding().title.clone()),
        )
        .replace(
            "%ASTERYGGDRASIL_DESCRIPTION%",
            &escape_html(runtime_config.branding().description.clone()),
        )
        .replace(
            "%ASTERYGGDRASIL_FAVICON_URL%",
            &escape_html(runtime_config.branding().favicon_url.clone()),
        )
        .replace(
            "%ASTERYGGDRASIL_WORDMARK_DARK_URL%",
            &escape_html(runtime_config.branding().wordmark_dark_url.clone()),
        )
        .replace(
            "%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%",
            &escape_html(runtime_config.branding().wordmark_light_url.clone()),
        )
        .replace("%ASTERYGGDRASIL_CSP%", &escape_html(FRONTEND_CSP_META));
    strip_empty_preload_lines(&rendered)
}

/// Drops image preload tags whose URL placeholder resolved to empty (branding
/// without wordmarks), so the browser never preloads the document itself.
fn strip_empty_preload_lines(html: &str) -> String {
    html.split_inclusive('\n')
        .filter(|line| {
            let trimmed = line.trim();
            !(trimmed.starts_with("<link")
                && trimmed.contains("rel=\"preload\"")
                && trimmed.contains("href=\"\""))
        })
        .collect()
}

/// 200 page used by the external-redirect landing mode for `/`: browsers
/// follow the meta refresh, launchers still read the ALI header on a final
/// 200 response.
pub(super) fn redirect_bridge_page(target: &str, state: &AppState) -> String {
    let target = escape_html(target);
    let title = escape_html(state.runtime_config().branding().title.clone());
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"refresh\" content=\"0; url={target}\">\
         <title>{title}</title></head>\
         <body><p><a href=\"{target}\">{target}</a></p></body></html>\n"
    )
}

pub(super) fn html_response(body: String, csp: &str) -> HttpResponse {
    HttpResponse::Ok()
        .insert_header(("Content-Security-Policy", csp.to_string()))
        .insert_header((ALI_HEADER, DEFAULT_YGGDRASIL_API_ROOT_ALI))
        .insert_header((header::CACHE_CONTROL, HTML_CACHE_CONTROL))
        .content_type("text/html; charset=utf-8")
        .body(body)
}

pub(super) fn redirect_response(location: &str) -> HttpResponse {
    HttpResponse::Found()
        .insert_header((header::LOCATION, location.to_string()))
        .insert_header((ALI_HEADER, DEFAULT_YGGDRASIL_API_ROOT_ALI))
        .insert_header((header::CACHE_CONTROL, HTML_CACHE_CONTROL))
        .finish()
}

pub(super) fn not_found() -> HttpResponse {
    HttpResponse::NotFound().body(FILE_NOT_FOUND_MESSAGE)
}

pub(super) fn script_response(body: &'static str) -> HttpResponse {
    HttpResponse::Ok()
        .insert_header((header::CACHE_CONTROL, PWA_CACHE_CONTROL))
        .content_type("application/javascript")
        .body(body)
}

pub(super) fn is_html(path: &str) -> bool {
    path.ends_with(".html")
}

pub(super) fn is_pwa_file(path: &str) -> bool {
    matches!(path, "sw.js" | "registerSW.js" | "manifest.webmanifest")
        || (path.starts_with("workbox-") && path.ends_with(".js"))
}

pub(super) fn app_cache_control(path: &str) -> &'static str {
    if path.starts_with("assets/") {
        IMMUTABLE_ASSET_CACHE_CONTROL
    } else if is_pwa_file(path) {
        PWA_CACHE_CONTROL
    } else {
        STATIC_ASSET_CACHE_CONTROL
    }
}

pub(super) fn content_type_for(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css",
        Some("js" | "mjs") => "application/javascript",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::strip_empty_preload_lines;

    #[test]
    fn drops_only_empty_preload_lines() {
        let html = "<head>\n\t<link rel=\"preload\" as=\"image\" href=\"\" media=\"(prefers-color-scheme: light)\" />\n\t<link rel=\"preload\" as=\"image\" href=\"/dark.svg\" media=\"(prefers-color-scheme: dark)\" />\n</head>\n";
        let cleaned = strip_empty_preload_lines(html);
        assert!(!cleaned.contains("href=\"\""));
        assert!(cleaned.contains("href=\"/dark.svg\""));
        assert!(cleaned.contains("<head>"));
    }
}
