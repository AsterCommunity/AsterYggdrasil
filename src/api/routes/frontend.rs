//! Frontend asset routes.
//!
//! The backend serves the built panel from embedded assets while allowing a
//! local override directory for deployments that ship a customized frontend.
//! `index.html` is treated as a runtime template: branding, CSP, and process
//! startup values that must be available before the first API request are
//! injected through stable placeholders.

use crate::api::cache::{conditional_response, weak_etag_for_bytes};
use crate::config::{branding, yggdrasil::DEFAULT_YGGDRASIL_API_ROOT_ALI};
use crate::runtime::AppState;
use actix_web::{HttpRequest, HttpResponse, web, web::Bytes};
use aster_forge_utils::html::escape_html;
use rust_embed::Embed;
#[cfg(not(debug_assertions))]
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(not(debug_assertions))]
use std::sync::OnceLock;

#[derive(Embed)]
#[folder = "frontend-panel/dist/"]
struct FrontendAssets;

/// Per-file weak ETags for embedded assets, computed once on first use.
///
/// Embedded bytes are fixed at compile time, so their SHA-256 digests are
/// stable for the process lifetime; budgeting them once keeps conditional
/// requests (including every service-worker `no-cache` revalidation) free of
/// per-request hashing.
#[cfg(not(debug_assertions))]
static EMBEDDED_ETAGS: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Looks up the precomputed ETag of an embedded asset from the digest table.
#[cfg(not(debug_assertions))]
fn embedded_etag(file_path: &str) -> Option<String> {
    let tags = EMBEDDED_ETAGS.get_or_init(|| {
        FrontendAssets::iter()
            .map(|path| {
                let etag = FrontendAssets::get(&path)
                    .map(|file| weak_etag_for_bytes(&file.data))
                    .unwrap_or_default();
                (path.into_owned(), etag)
            })
            .collect()
    });
    tags.get(file_path).cloned()
}

/// Computes the ETag for an embedded asset from the same read the response
/// will serve.
///
/// Debug builds read assets from the filesystem (rust-embed without
/// `debug-embed`), so a second read could pair an updated body with a stale
/// validator if the dist directory changed in between; the digest must come
/// from these exact bytes. Release builds embed at compile time, so the
/// precomputed table is authoritative.
fn embedded_etag_for_asset(file_path: &str, data: &[u8]) -> String {
    #[cfg(debug_assertions)]
    {
        let _ = file_path;
        weak_etag_for_bytes(data)
    }
    #[cfg(not(debug_assertions))]
    {
        embedded_etag(file_path).unwrap_or_else(|| weak_etag_for_bytes(data))
    }
}

/// A frontend file ready to serve, with its content-derived ETag.
struct LoadedFrontendFile {
    bytes: Bytes,
    etag: String,
}

/// Frontend override directory used by deployments that replace embedded assets.
const CUSTOM_FRONTEND_DIR: &str = "./frontend-override";
const FILE_NOT_FOUND_MESSAGE: &str = "File not found";
const INDEX_CACHE_CONTROL: &str = "no-cache";
const IMMUTABLE_ASSET_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
const STATIC_ASSET_CACHE_CONTROL: &str = "public, max-age=86400";
const PWA_CACHE_CONTROL: &str = "no-cache";

/// CSP sent as a response header on every frontend HTML response; the header variant
/// is stricter than the meta variant because it can carry `frame-ancestors`.
pub const FRONTEND_CSP_HEADER: &str = concat!(
    "default-src 'self'; ",
    "base-uri 'self'; ",
    "object-src 'none'; ",
    "frame-ancestors 'self'; ",
    "script-src 'self' 'unsafe-inline'; ",
    "style-src 'self' 'unsafe-inline'; ",
    "img-src 'self' data: blob: http: https:; ",
    "font-src 'self' data:; ",
    // Presigned upload/download URLs and deployment-specific integrations may
    // point at external object storage, so the panel must be allowed to connect
    // to arbitrary HTTP(S) and WebSocket endpoints.
    "connect-src 'self' http: https: ws: wss:; ",
    "media-src 'self' blob:; ",
    "worker-src 'self' blob:; ",
    "frame-src 'self' http: https:; ",
    "manifest-src 'self'"
);

/// CSP injected into the `index.html` `<meta>` tag as defense in depth; `frame-ancestors`
/// is not valid in meta policies and is only enforced by [`FRONTEND_CSP_HEADER`].
pub const FRONTEND_CSP_META: &str = concat!(
    "default-src 'self'; ",
    "base-uri 'self'; ",
    "object-src 'none'; ",
    "script-src 'self' 'unsafe-inline'; ",
    "style-src 'self' 'unsafe-inline'; ",
    "img-src 'self' data: blob: http: https:; ",
    "font-src 'self' data:; ",
    // Meta CSP cannot carry frame-ancestors; that policy is enforced by the
    // response header variant above.
    "connect-src 'self' http: https: ws: wss:; ",
    "media-src 'self' blob:; ",
    "worker-src 'self' blob:; ",
    "frame-src 'self' http: https:; ",
    "manifest-src 'self'"
);

/// Handlers serving the embedded web panel, preferring the `frontend-override`
/// directory over compiled-in assets so deployments can ship a customized frontend.
pub struct FrontendService;

impl FrontendService {
    /// Loads from the override directory first, then falls back to embedded assets.
    async fn load_file(file_path: &str) -> Option<LoadedFrontendFile> {
        if file_path.contains("..") {
            return None;
        }

        // Cheap synchronous existence probe: most deployments ship no
        // override directory, and skipping the read avoids a blocking-pool
        // round trip per request just to discover the miss.
        let custom_path = PathBuf::from(CUSTOM_FRONTEND_DIR).join(file_path);
        if custom_path.exists()
            && let Ok(data) = tokio::fs::read(&custom_path).await
        {
            tracing::trace!("serving from custom dir: {file_path}");
            let etag = weak_etag_for_bytes(&data);
            return Some(LoadedFrontendFile {
                bytes: Bytes::from(data),
                etag,
            });
        }

        let asset = FrontendAssets::get(file_path)?;
        let etag = embedded_etag_for_asset(file_path, &asset.data);
        let bytes = match asset.data {
            std::borrow::Cow::Borrowed(slice) => Bytes::from_static(slice),
            std::borrow::Cow::Owned(value) => Bytes::from(value),
        };
        Some(LoadedFrontendFile { bytes, etag })
    }

    /// Serves index.html and replaces runtime configuration placeholders.
    async fn serve_index(state: &AppState) -> HttpResponse {
        let html = match Self::load_file("index.html").await {
            Some(file) => String::from_utf8_lossy(&file.bytes).into_owned(),
            None => include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/frontend-panel/dist/index.html"
            ))
            .to_string(),
        };

        let processed = html
            .replace("%ASTERYGGDRASIL_VERSION%", env!("CARGO_PKG_VERSION"))
            .replace(
                "%ASTERYGGDRASIL_TITLE%",
                &escape_html(branding::title_or_default(state.runtime_config())),
            )
            .replace(
                "%ASTERYGGDRASIL_DESCRIPTION%",
                &escape_html(branding::description_or_default(state.runtime_config())),
            )
            .replace(
                "%ASTERYGGDRASIL_FAVICON_URL%",
                &escape_html(branding::favicon_url_or_default(state.runtime_config())),
            )
            .replace(
                "%ASTERYGGDRASIL_WORDMARK_DARK_URL%",
                &escape_html(branding::wordmark_dark_url_or_default(
                    state.runtime_config(),
                )),
            )
            .replace(
                "%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%",
                &escape_html(branding::wordmark_light_url_or_default(
                    state.runtime_config(),
                )),
            )
            .replace("%ASTERYGGDRASIL_CSP%", &escape_html(FRONTEND_CSP_META));

        HttpResponse::Ok()
            .insert_header(("Content-Security-Policy", FRONTEND_CSP_HEADER))
            .insert_header((
                "X-Authlib-Injector-API-Location",
                DEFAULT_YGGDRASIL_API_ROOT_ALI,
            ))
            .insert_header(("Cache-Control", INDEX_CACHE_CONTROL))
            .content_type("text/html; charset=utf-8")
            .body(processed)
    }

    /// Serves the panel entry page with branding, CSP, and CSRF placeholders
    /// filled in from runtime configuration.
    pub async fn handle_index(state: web::Data<AppState>, _req: HttpRequest) -> HttpResponse {
        Self::serve_index(state.get_ref()).await
    }

    /// Serves hashed Vite build assets from `/assets/` with immutable long-lived
    /// caching; missing files return 404 rather than falling back to SPA HTML.
    pub async fn handle_assets(req: HttpRequest) -> HttpResponse {
        let path = req.match_info().query("path");
        let asset_path = format!("assets/{path}");
        let content_type = Self::get_content_type(path);

        match Self::load_file(&asset_path).await {
            Some(file) => conditional_response(
                &req,
                file.bytes,
                &file.etag,
                content_type,
                IMMUTABLE_ASSET_CACHE_CONTROL,
            ),
            None => HttpResponse::NotFound().body(FILE_NOT_FOUND_MESSAGE),
        }
    }

    /// Serves static panel assets from `/static/` with day-long caching and
    /// ETag revalidation.
    pub async fn handle_static(req: HttpRequest) -> HttpResponse {
        let path = req.match_info().query("path");
        let asset_path = format!("static/{path}");
        let content_type = Self::get_content_type(path);

        match Self::load_file(&asset_path).await {
            Some(file) => conditional_response(
                &req,
                file.bytes,
                &file.etag,
                content_type,
                STATIC_ASSET_CACHE_CONTROL,
            ),
            None => HttpResponse::NotFound().body(FILE_NOT_FOUND_MESSAGE),
        }
    }

    /// Serves `favicon.svg`, falling back to an empty SVG body so the route
    /// always answers with an image response.
    pub async fn handle_favicon(req: HttpRequest) -> HttpResponse {
        match Self::load_file("favicon.svg").await {
            Some(file) => conditional_response(
                &req,
                file.bytes,
                &file.etag,
                "image/svg+xml",
                STATIC_ASSET_CACHE_CONTROL,
            ),
            None => HttpResponse::Ok()
                .insert_header(("Cache-Control", STATIC_ASSET_CACHE_CONTROL))
                .content_type("image/svg+xml")
                .body(Bytes::new()),
        }
    }

    /// Catch-all route serving `index.html` so client-side SPA routes render
    /// on direct navigation; must stay registered last.
    pub async fn handle_spa_fallback(
        state: web::Data<AppState>,
        _req: HttpRequest,
    ) -> HttpResponse {
        Self::serve_index(state.get_ref()).await
    }

    /// Serves PWA files (`registerSW.js`, `sw.js`, workbox chunks, and the web manifest)
    /// with `no-cache` so service worker updates are picked up immediately.
    pub async fn handle_pwa_file(req: HttpRequest) -> HttpResponse {
        let filename = req.uri().path().trim_start_matches('/');
        let content_type = Self::get_content_type(filename);
        match Self::load_file(filename).await {
            Some(file) => conditional_response(
                &req,
                file.bytes,
                &file.etag,
                content_type,
                PWA_CACHE_CONTROL,
            ),
            None => HttpResponse::NotFound().body(FILE_NOT_FOUND_MESSAGE),
        }
    }

    fn get_content_type(path: &str) -> &'static str {
        match path.rsplit('.').next() {
            Some("css") => "text/css",
            Some("js" | "mjs") => "application/javascript",
            Some("json") => "application/json",
            Some("webmanifest") => "application/manifest+json",
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("gif") => "image/gif",
            Some("svg") => "image/svg+xml",
            Some("ico") => "image/x-icon",
            Some("woff") => "font/woff",
            Some("woff2") => "font/woff2",
            Some("ttf") => "font/ttf",
            _ => "application/octet-stream",
        }
    }
}

/// Frontend routes mounted at `/`; this scope must be registered last.
pub fn routes() -> actix_web::Scope {
    web::scope("")
        .route("/", web::get().to(FrontendService::handle_index))
        .route(
            "/assets/{path:.*}",
            web::get().to(FrontendService::handle_assets),
        )
        .route(
            "/static/{path:.*}",
            web::get().to(FrontendService::handle_static),
        )
        .route(
            "/favicon.svg",
            web::get().to(FrontendService::handle_favicon),
        )
        // PWA files: sw.js, workbox-*.js, and manifest.webmanifest.
        .route(
            "/registerSW.js",
            web::get().to(FrontendService::handle_pwa_file),
        )
        .route("/sw.js", web::get().to(FrontendService::handle_pwa_file))
        .route(
            "/manifest.webmanifest",
            web::get().to(FrontendService::handle_pwa_file),
        )
        .route(
            "/{filename:workbox-[^/]*}",
            web::get().to(FrontendService::handle_pwa_file),
        )
        // SPA fallback must be registered last.
        .route(
            "/{path:.*}",
            web::get().to(FrontendService::handle_spa_fallback),
        )
}

#[cfg(test)]
mod tests {
    use super::{FrontendAssets, routes};
    use actix_web::{
        App,
        http::{StatusCode, header},
        test,
    };

    #[actix_web::test]
    async fn asset_requests_do_not_fall_back_to_spa() {
        let app = test::init_service(App::new().service(routes())).await;
        let req = test::TestRequest::get()
            .uri("/assets/__missing_test_asset__.js")
            .to_request();

        let resp = test::call_service(&app, req).await;

        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[actix_web::test]
    async fn hashed_assets_are_served_with_immutable_cache_control() {
        let asset = FrontendAssets::iter()
            .find(|path| path.starts_with("assets/"))
            .expect("frontend dist should include at least one hashed asset");
        let route = asset
            .strip_prefix("assets/")
            .expect("asset path should have assets prefix");
        let app = test::init_service(App::new().service(routes())).await;
        let req = test::TestRequest::get()
            .uri(&format!("/assets/{route}"))
            .to_request();

        let resp = test::call_service(&app, req).await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("public, max-age=31536000, immutable")
        );
    }

    #[actix_web::test]
    async fn static_assets_are_served_with_short_cache_control() {
        let asset = FrontendAssets::iter()
            .find(|path| path.starts_with("static/"))
            .expect("frontend dist should include at least one static asset");
        let route = asset
            .strip_prefix("static/")
            .expect("asset path should have static prefix");
        let app = test::init_service(App::new().service(routes())).await;
        let req = test::TestRequest::get()
            .uri(&format!("/static/{route}"))
            .to_request();

        let resp = test::call_service(&app, req).await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("public, max-age=86400")
        );
    }

    #[actix_web::test]
    async fn static_image_requests_support_etag_revalidation() {
        let asset = FrontendAssets::iter()
            .find(|path| path.starts_with("static/") && path.ends_with(".png"))
            .expect("frontend dist should include at least one static image");
        let route = asset
            .strip_prefix("static/")
            .expect("asset path should have static prefix");
        let app = test::init_service(App::new().service(routes())).await;
        let req = test::TestRequest::get()
            .uri(&format!("/static/{route}"))
            .to_request();

        let resp = test::call_service(&app, req).await;

        assert_eq!(resp.status(), StatusCode::OK);
        let etag = resp
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .expect("static image response should include etag")
            .to_owned();

        let req = test::TestRequest::get()
            .uri(&format!("/static/{route}"))
            .insert_header((header::IF_NONE_MATCH, etag))
            .to_request();
        let resp = test::call_service(&app, req).await;

        assert_eq!(resp.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("public, max-age=86400")
        );
    }

    #[actix_web::test]
    async fn pwa_files_are_revalidated() {
        let app = test::init_service(App::new().service(routes())).await;
        let req = test::TestRequest::get().uri("/sw.js").to_request();

        let resp = test::call_service(&app, req).await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-cache")
        );
    }

    #[actix_web::test]
    async fn pwa_register_script_does_not_fall_back_to_spa() {
        let app = test::init_service(App::new().service(routes())).await;
        let req = test::TestRequest::get().uri("/registerSW.js").to_request();

        let resp = test::call_service(&app, req).await;
        let status = resp.status();
        let content_type = resp
            .headers()
            .get(actix_web::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();

        assert_ne!(status, StatusCode::OK);
        assert!(
            !content_type.starts_with("text/html"),
            "registerSW.js must not be served as SPA HTML"
        );
    }
}
