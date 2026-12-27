//! Frontend asset routes.
//!
//! The site is split by the first request path segment:
//!
//! - `/app/**` is the player/admin single-page app. It is served from the
//!   embedded build or from `frontend.app_dir`; unknown app paths always get
//!   the app shell so the client router decides what to render.
//! - Every other non-backend path belongs to the landing side. The built-in
//!   landing is the app's own public pages: `/` and the public texture library
//!   (`/textures`, `/textures/{id}`, the addresses earlier releases published)
//!   serve the app shell, whose router renders them. A deployment can
//!   instead serve its own site from `frontend.landing_dir`, send `/` to the
//!   app, or point at an external site (`frontend.landing_mode`). Unknown
//!   extensionless landing paths redirect to `/`; missing files answer 404.
//!
//! A configured directory replaces its side wholesale: missing files are not
//! filled in from the embedded build, so a partial override can never mix two
//! builds' hashed assets. Directory lookups are confined to the canonical root
//! (symlinks may not escape it), and dot-files are never served.
//!
//! HTML responses are runtime templates (branding, CSP, version placeholders)
//! and always carry `X-Authlib-Injector-API-Location`, so launchers that are
//! given the bare site URL keep discovering the Yggdrasil API whichever
//! landing mode is active. Launchers read that header from the final response
//! after following redirects (HMCL `NetworkUtils.resolveConnection`, PCL-CE
//! `ApiLocation` via `HEAD`), which is why the external-redirect landing mode
//! answers `/` with a 200 bridge page instead of a 3xx.

mod assets;
mod render;
#[cfg(test)]
mod tests;

use crate::api::cache::conditional_response;
use crate::config::frontend::{APP_BASE_PATH, FrontendConfig, LandingMode};
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use actix_web::{
    HttpRequest, HttpResponse, Route, guard,
    http::header,
    web::{self, Bytes},
};
use std::path::Path;

#[cfg(test)]
use assets::is_app_base_build;
use assets::sanitize_relative_path;
use assets::{
    AssetRoot, is_builtin_landing_page, legacy_override_root, looks_like_file, resolve_root,
};
use render::{
    IMMUTABLE_ASSET_CACHE_CONTROL, STATIC_ASSET_CACHE_CONTROL, app_cache_control, content_type_for,
    html_response, is_html, is_pwa_file, not_found, redirect_bridge_page, redirect_response,
    render_template, script_response,
};

/// Landing directories are arbitrary static sites whose file names are not
/// guaranteed to be content-hashed, so their assets revalidate hourly.
const LANDING_DIR_ASSET_CACHE_CONTROL: &str = "public, max-age=3600";

/// First path segments owned by backend routes. The landing fallback never
/// answers them, so an unknown API path stays a 404 instead of turning into
/// a landing redirect.
const RESERVED_BACKEND_SEGMENTS: &[&str] = &["api", "health", "api-docs", "swagger-ui"];

/// Service worker served at the legacy root scope `/sw.js`.
///
/// Releases before the `/app` split registered the panel's service worker
/// with scope `/` and an `index.html` navigation fallback; left alone it would
/// keep answering every navigation with the old cached app shell. Browsers
/// re-fetch the registered script on navigation, receive this one, and it
/// removes itself together with the root-scoped caches, then reloads open
/// pages so they reach the live server.
///
/// The same cleanup covers `/registerSW.js` (the page-side unregister script
/// below), which stale cached pages still load.
// TODO(1.0): remove the `/sw.js` and `/registerSW.js` retirement routes; remove when
// v0.1.0-beta.4 ships (the routes ship in v0.1.0-beta.3, and a browser that visited a
// pre-`/app` release cleans itself up on its first navigation after the instance upgraded —
// there is no server-side way to tell that every stale browser has navigated once).
const LEGACY_ROOT_SERVICE_WORKER: &str = r#"// Retires the service worker registered at "/" by releases before the /app split.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => {
	event.waitUntil(
		(async () => {
			const scope = self.registration.scope;
			const keys = await caches.keys();
			await Promise.all(
				keys
					.filter((key) => key === "asset-chunks" || key.endsWith(scope))
					.map((key) => caches.delete(key)),
			);
			await self.registration.unregister();
			const windows = await self.clients.matchAll({ type: "window" });
			for (const client of windows) client.navigate(client.url);
		})(),
	);
});
"#;

/// Legacy `/registerSW.js`: unregisters any root-scoped registration from page
/// context, so a stale cached page that still loads it cleans up as well.
const LEGACY_ROOT_REGISTER_SCRIPT: &str = r#"if ("serviceWorker" in navigator) {
	navigator.serviceWorker.getRegistrations().then((registrations) => {
		for (const registration of registrations) {
			if (new URL(registration.scope).pathname === "/") registration.unregister();
		}
	});
}

"#;

/// CSP sent as a response header on every frontend HTML response; the header variant
/// is stricter than the meta variant because it can carry `frame-ancestors`.
pub const FRONTEND_CSP_HEADER: &str = concat!(
    "default-src 'self'; ",
    "base-uri 'self'; ",
    "object-src 'none'; ",
    "frame-ancestors 'self'; ",
    "script-src 'self'; ",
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
    "script-src 'self'; ",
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

/// Returns whether `path` belongs to a backend route family that the frontend
/// fallback must never answer (API, health, API docs).
pub fn is_reserved_backend_path(path: &str) -> bool {
    let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
    RESERVED_BACKEND_SEGMENTS.contains(&first)
}

/// How the landing side answers.
#[derive(Debug, Clone)]
enum LandingSite {
    /// `/` and the texture library serve the app shell, which renders the
    /// public home page and the library ([`is_builtin_landing_page`]).
    AppHome,
    /// A deployment-provided static site.
    Root(AssetRoot),
    Disabled,
    Redirect(String),
}

/// Resolved frontend serving configuration, built once at startup.
#[derive(Debug, Clone)]
pub struct FrontendSite {
    app: AssetRoot,
    landing: LandingSite,
    landing_csp: Option<String>,
}

impl FrontendSite {
    /// Embedded app and embedded landing page: the default deployment.
    pub fn embedded() -> Self {
        Self {
            app: AssetRoot::Embedded,
            landing: LandingSite::AppHome,
            landing_csp: None,
        }
    }

    /// Resolves the static `[frontend]` configuration, validating configured
    /// directories (they must exist and contain `index.html`).
    pub fn from_config(config: &FrontendConfig) -> Result<Self> {
        let app = if config.app_dir.trim().is_empty() {
            legacy_override_root()?.unwrap_or(AssetRoot::Embedded)
        } else {
            AssetRoot::Directory(resolve_root(
                Path::new(&config.app_dir),
                "frontend.app_dir",
            )?)
        };
        let landing = match config.landing_mode {
            LandingMode::Builtin => LandingSite::AppHome,
            LandingMode::Dir => LandingSite::Root(AssetRoot::Directory(resolve_root(
                Path::new(&config.landing_dir),
                "frontend.landing_dir",
            )?)),
            LandingMode::Disabled => LandingSite::Disabled,
            // Send the parsed absolute URL, not the configured spelling:
            // `https:host/path` parses but browsers resolve it relative to us.
            LandingMode::Redirect => LandingSite::Redirect(
                url::Url::parse(config.landing_redirect_url.trim())
                    .map_err(|_| {
                        AsterError::config_error(
                            "frontend.landing_redirect_url must be an absolute http(s) URL",
                        )
                    })?
                    .to_string(),
            ),
        };
        let landing_csp = Some(config.landing_csp.trim())
            .filter(|csp| !csp.is_empty())
            .map(str::to_string);
        Ok(Self {
            app,
            landing,
            landing_csp,
        })
    }

    fn landing_csp_header(&self) -> &str {
        self.landing_csp.as_deref().unwrap_or(FRONTEND_CSP_HEADER)
    }

    async fn serve_app(&self, state: &AppState, req: &HttpRequest, tail: &str) -> HttpResponse {
        let Some(relative) = sanitize_relative_path(tail) else {
            return not_found();
        };
        if relative.is_empty() || relative == "index.html" {
            return self.serve_app_index(state).await;
        }
        if let Some(file) = self.app.load(&relative).await {
            if is_html(&relative) {
                return html_response(
                    render_template(&String::from_utf8_lossy(&file.bytes), state),
                    FRONTEND_CSP_HEADER,
                );
            }
            return conditional_response(
                req,
                file.bytes,
                &file.etag,
                content_type_for(&relative),
                app_cache_control(&relative),
            );
        }
        // Hashed chunks and service-worker files must fail loudly: answering
        // them with HTML would poison the module loader and the SW registry.
        if relative.starts_with("assets/") || is_pwa_file(&relative) {
            return not_found();
        }
        self.serve_app_index(state).await
    }

    async fn serve_app_index(&self, state: &AppState) -> HttpResponse {
        match self.app.load("index.html").await {
            Some(file) => html_response(
                render_template(&String::from_utf8_lossy(&file.bytes), state),
                FRONTEND_CSP_HEADER,
            ),
            None => not_found(),
        }
    }

    async fn serve_landing(&self, state: &AppState, req: &HttpRequest, path: &str) -> HttpResponse {
        if is_reserved_backend_path(path) {
            return not_found();
        }
        let Some(relative) = sanitize_relative_path(path) else {
            return not_found();
        };
        match &self.landing {
            LandingSite::AppHome if relative.is_empty() => self.serve_app_index(state).await,
            LandingSite::AppHome if looks_like_file(&relative) => not_found(),
            LandingSite::AppHome if is_builtin_landing_page(&relative) => {
                self.serve_app_index(state).await
            }
            LandingSite::AppHome => redirect_response("/"),
            LandingSite::Root(root) => self.serve_landing_root(root, state, req, &relative).await,
            LandingSite::Disabled if looks_like_file(&relative) => not_found(),
            LandingSite::Disabled => redirect_response(APP_BASE_PATH),
            LandingSite::Redirect(_) if looks_like_file(&relative) => not_found(),
            LandingSite::Redirect(target) if relative.is_empty() => html_response(
                redirect_bridge_page(target, state),
                self.landing_csp_header(),
            ),
            LandingSite::Redirect(target) => redirect_response(target),
        }
    }

    async fn serve_landing_root(
        &self,
        root: &AssetRoot,
        state: &AppState,
        req: &HttpRequest,
        relative: &str,
    ) -> HttpResponse {
        let page = if relative.is_empty() {
            "index.html".to_string()
        } else {
            relative.to_string()
        };
        if let Some(file) = root.load(&page).await {
            if is_html(&page) {
                return html_response(
                    render_template(&String::from_utf8_lossy(&file.bytes), state),
                    self.landing_csp_header(),
                );
            }
            let cache_control = if root.is_directory() {
                LANDING_DIR_ASSET_CACHE_CONTROL
            } else if page.starts_with("assets/") {
                IMMUTABLE_ASSET_CACHE_CONTROL
            } else {
                STATIC_ASSET_CACHE_CONTROL
            };
            return conditional_response(
                req,
                file.bytes,
                &file.etag,
                content_type_for(&page),
                cache_control,
            );
        }
        if relative.is_empty() {
            return not_found();
        }
        // Static site generators emit `about/index.html` for `/about` (and
        // `v1.2/index.html` for `/v1.2/`), so a directory index wins before
        // the extension decides between a missing file and an unknown page.
        if let Some(file) = root.load(&format!("{relative}/index.html")).await {
            if !req.path().ends_with('/') {
                // Relative URLs in the page resolve against the directory.
                // Built from the sanitized path (single leading slash), never
                // the raw request path: `//host` would be protocol-relative.
                let query = req.query_string();
                let location = if query.is_empty() {
                    format!("/{relative}/")
                } else {
                    format!("/{relative}/?{query}")
                };
                return redirect_response(&location);
            }
            return html_response(
                render_template(&String::from_utf8_lossy(&file.bytes), state),
                self.landing_csp_header(),
            );
        }
        if looks_like_file(relative) {
            return not_found();
        }
        redirect_response("/")
    }
}

/// Handlers serving the app and landing roots.
pub struct FrontendService;

impl FrontendService {
    /// `/`: the landing home page in every landing mode.
    pub async fn handle_landing_home(
        site: web::Data<FrontendSite>,
        state: web::Data<AppState>,
        req: HttpRequest,
    ) -> HttpResponse {
        site.serve_landing(state.get_ref(), &req, "").await
    }

    /// Any other non-app, non-backend path: landing files, landing pages, or
    /// a redirect home.
    pub async fn handle_landing_path(
        site: web::Data<FrontendSite>,
        state: web::Data<AppState>,
        req: HttpRequest,
    ) -> HttpResponse {
        let path = req.match_info().query("path").to_string();
        site.serve_landing(state.get_ref(), &req, &path).await
    }

    /// `/app` and `/app/**`: app files, or the app shell for client routes.
    pub async fn handle_app(
        site: web::Data<FrontendSite>,
        state: web::Data<AppState>,
        req: HttpRequest,
    ) -> HttpResponse {
        let tail = req.match_info().query("tail").to_string();
        site.serve_app(state.get_ref(), &req, &tail).await
    }

    /// `/static/**`: app public files (external-auth logos, error art). The
    /// root-level path is kept because stored branding/provider URLs use it.
    pub async fn handle_static(site: web::Data<FrontendSite>, req: HttpRequest) -> HttpResponse {
        let Some(relative) = sanitize_relative_path(req.match_info().query("path")) else {
            return not_found();
        };
        if relative.is_empty() {
            return not_found();
        }
        let path = format!("static/{relative}");
        match site.app.load(&path).await {
            Some(file) => conditional_response(
                &req,
                file.bytes,
                &file.etag,
                content_type_for(&path),
                STATIC_ASSET_CACHE_CONTROL,
            ),
            None => not_found(),
        }
    }

    /// `/favicon.svg` from the app root, falling back to an empty SVG body so
    /// the route always answers with an image response.
    pub async fn handle_favicon(site: web::Data<FrontendSite>, req: HttpRequest) -> HttpResponse {
        match site.app.load("favicon.svg").await {
            Some(file) => conditional_response(
                &req,
                file.bytes,
                &file.etag,
                "image/svg+xml",
                STATIC_ASSET_CACHE_CONTROL,
            ),
            None => HttpResponse::Ok()
                .insert_header((header::CACHE_CONTROL, STATIC_ASSET_CACHE_CONTROL))
                .content_type("image/svg+xml")
                .body(Bytes::new()),
        }
    }

    /// `/sw.js`: self-unregistering worker retiring the legacy root scope.
    pub async fn handle_legacy_service_worker() -> HttpResponse {
        script_response(LEGACY_ROOT_SERVICE_WORKER)
    }

    /// `/registerSW.js`: page-side cleanup of the legacy root registration.
    pub async fn handle_legacy_register_script() -> HttpResponse {
        script_response(LEGACY_ROOT_REGISTER_SCRIPT)
    }
}

/// `GET` and `HEAD` (launchers probe the site root with either).
fn page() -> Route {
    web::route().guard(guard::Any(guard::Get()).or(guard::Head()))
}

/// Frontend routes mounted at `/`; this scope must be registered last.
pub fn routes(site: web::Data<FrontendSite>) -> actix_web::Scope {
    web::scope("")
        .app_data(site)
        .route("/", page().to(FrontendService::handle_landing_home))
        .route("/app", page().to(FrontendService::handle_app))
        .route("/app/{tail:.*}", page().to(FrontendService::handle_app))
        .route(
            "/static/{path:.*}",
            page().to(FrontendService::handle_static),
        )
        .route("/favicon.svg", page().to(FrontendService::handle_favicon))
        .route(
            "/sw.js",
            page().to(FrontendService::handle_legacy_service_worker),
        )
        .route(
            "/registerSW.js",
            page().to(FrontendService::handle_legacy_register_script),
        )
        // Landing fallback must be registered last.
        .route(
            "/{path:.*}",
            page().to(FrontendService::handle_landing_path),
        )
}
