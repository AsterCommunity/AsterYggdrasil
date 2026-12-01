use super::{
    FRONTEND_CSP_HEADER, FrontendSite, is_reserved_backend_path, routes, sanitize_relative_path,
};
use crate::config::frontend::{FrontendConfig, LandingMode};
use actix_web::{
    App,
    dev::{Service, ServiceResponse},
    http::{Method, StatusCode, header},
    test as actix_test, web,
};
use std::path::{Path, PathBuf};

const ALI: &str = "x-authlib-injector-api-location";

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "asteryggdrasil-frontend-{name}-{}-{}",
            std::process::id(),
            rand_suffix()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, relative: &str, body: &str) -> &Self {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
        self
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rand_suffix() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

fn app_root() -> TempRoot {
    let root = TempRoot::new("app");
    root.write(
        "index.html",
        "<html><title>%ASTERYGGDRASIL_TITLE%</title><body>custom-app</body></html>",
    )
    .write("assets/app-abc123.js", "console.log('app')")
    .write("sw.js", "// app sw")
    .write("static/images/logo.png", "png-bytes")
    .write("favicon.svg", "<svg/>");
    root
}

fn landing_root() -> TempRoot {
    let root = TempRoot::new("landing");
    root.write(
        "index.html",
        "<html><title>%ASTERYGGDRASIL_TITLE%</title><body>custom-landing</body></html>",
    )
    .write("about/index.html", "<html><body>about-page</body></html>")
    .write("robots.txt", "User-agent: *")
    .write("assets/site.css", "body{}")
    .write(".env", "SECRET=1");
    root
}

fn config(
    app_dir: Option<&Path>,
    landing_mode: LandingMode,
    landing_dir: Option<&Path>,
) -> FrontendConfig {
    FrontendConfig {
        app_dir: app_dir.map(|p| p.display().to_string()).unwrap_or_default(),
        landing_mode,
        landing_dir: landing_dir
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        landing_redirect_url: "https://mc.example.com/home".to_string(),
        landing_csp: String::new(),
    }
}

macro_rules! frontend_app {
    ($site:expr) => {{
        let state = crate::runtime::test_support::setup_state().await;
        actix_test::init_service(
            App::new()
                .app_data(web::Data::new(state))
                .service(routes(web::Data::new($site))),
        )
        .await
    }};
}

async fn call<S>(app: &S, method: Method, uri: &str) -> ServiceResponse
where
    S: Service<actix_http::Request, Response = ServiceResponse, Error = actix_web::Error>,
{
    actix_test::call_service(
        app,
        actix_test::TestRequest::default()
            .method(method)
            .uri(uri)
            .to_request(),
    )
    .await
}

fn header_value(resp: &ServiceResponse, name: impl header::AsHeaderName) -> Option<&str> {
    resp.headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

async fn body_text(resp: ServiceResponse) -> String {
    String::from_utf8(actix_test::read_body(resp).await.to_vec()).unwrap()
}

#[test]
fn sanitize_rejects_traversal_and_dot_files() {
    assert_eq!(sanitize_relative_path("").as_deref(), Some(""));
    assert_eq!(sanitize_relative_path("a//b/").as_deref(), Some("a/b"));
    assert_eq!(
        sanitize_relative_path("assets/app..min.js").as_deref(),
        Some("assets/app..min.js")
    );
    assert_eq!(
        sanitize_relative_path(".well-known/security.txt").as_deref(),
        Some(".well-known/security.txt")
    );
    for raw in [
        "..",
        "../etc/passwd",
        "a/../../b",
        "./index.html",
        ".env",
        "a/.git/config",
        "a\\..\\b",
        "c:/windows",
        "a\0b",
    ] {
        assert_eq!(sanitize_relative_path(raw), None, "{raw:?}");
    }
}

#[test]
fn reserved_backend_paths_cover_api_health_and_docs() {
    for path in [
        "/api",
        "/api/v1/x",
        "/api/yggdrasil/",
        "/health",
        "/health/ready",
        "/api-docs/openapi.json",
        "/swagger-ui/",
    ] {
        assert!(is_reserved_backend_path(path), "{path}");
    }
    for path in ["/", "/app", "/apiary", "/textures", "/healthy"] {
        assert!(!is_reserved_backend_path(path), "{path}");
    }
}

#[actix_web::test]
async fn embedded_root_serves_landing_with_authlib_header_for_get_and_head() {
    let app = frontend_app!(FrontendSite::embedded());
    for method in [Method::GET, Method::HEAD] {
        let resp = call(&app, method.clone(), "/").await;
        assert_eq!(resp.status(), StatusCode::OK, "{method}");
        assert_eq!(
            header_value(&resp, ALI),
            Some("/api/yggdrasil/"),
            "{method}"
        );
        assert_eq!(
            header_value(&resp, "content-security-policy"),
            Some(FRONTEND_CSP_HEADER)
        );
        assert_eq!(header_value(&resp, header::CACHE_CONTROL), Some("no-cache"));
        assert!(
            header_value(&resp, header::CONTENT_TYPE)
                .unwrap()
                .starts_with("text/html")
        );
    }
}

#[actix_web::test]
async fn app_paths_always_get_the_app_shell_except_missing_assets() {
    let app = frontend_app!(FrontendSite::embedded());
    for uri in [
        "/app",
        "/app/",
        "/app/unknown",
        "/app/account/wardrobe",
        "/app/admin/users/1",
    ] {
        let resp = call(&app, Method::GET, uri).await;
        assert_eq!(resp.status(), StatusCode::OK, "{uri}");
        assert_eq!(header_value(&resp, ALI), Some("/api/yggdrasil/"), "{uri}");
        assert!(
            header_value(&resp, header::CONTENT_TYPE)
                .unwrap()
                .starts_with("text/html")
        );
    }
    for uri in [
        "/app/assets/__missing__.js",
        "/app/workbox-missing.js",
        "/app/../etc/passwd",
    ] {
        let resp = call(&app, Method::GET, uri).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

#[actix_web::test]
async fn unknown_landing_routes_redirect_home_and_files_do_not() {
    let app = frontend_app!(FrontendSite::embedded());
    for uri in ["/unknown", "/account", "/admin/users", "/login?next=x"] {
        let resp = call(&app, Method::GET, uri).await;
        assert_eq!(resp.status(), StatusCode::FOUND, "{uri}");
        assert_eq!(header_value(&resp, header::LOCATION), Some("/"), "{uri}");
    }
    for uri in [
        "/missing.png",
        "/assets/__missing__.js",
        "/manifest.webmanifest",
        "/.env",
    ] {
        let resp = call(&app, Method::GET, uri).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

#[actix_web::test]
async fn backend_paths_are_never_answered_by_the_landing_fallback() {
    let app = frontend_app!(FrontendSite::embedded());
    for uri in [
        "/api",
        "/api/v1/not-a-route",
        "/api/yggdrasil/unknown",
        "/health/unknown",
        "/api-docs/x",
        "/swagger-ui/",
    ] {
        let resp = call(&app, Method::GET, uri).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{uri}");
        assert!(header_value(&resp, header::LOCATION).is_none(), "{uri}");
    }
}

#[actix_web::test]
async fn legacy_root_service_worker_files_retire_the_old_scope() {
    let app = frontend_app!(FrontendSite::embedded());
    let resp = call(&app, Method::GET, "/sw.js").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(header_value(&resp, header::CACHE_CONTROL), Some("no-cache"));
    assert_eq!(
        header_value(&resp, header::CONTENT_TYPE),
        Some("application/javascript")
    );
    let body = body_text(resp).await;
    assert!(body.contains("skipWaiting") && body.contains("unregister()"));

    let resp = call(&app, Method::GET, "/registerSW.js").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(body_text(resp).await.contains("unregister()"));
}

#[actix_web::test]
async fn app_directory_replaces_embedded_build_wholesale() {
    let app_dir = app_root();
    let site = FrontendSite::from_config(&config(Some(app_dir.path()), LandingMode::Builtin, None))
        .unwrap();
    let app = frontend_app!(site);

    let resp = call(&app, Method::GET, "/app/account/profiles").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_text(resp).await;
    assert!(body.contains("custom-app"));
    assert!(
        !body.contains("%ASTERYGGDRASIL_TITLE%"),
        "templates are rendered"
    );

    // The built-in landing is the app's own public home page: `/` serves the
    // same (replaced) app shell, with the authlib-injector header.
    let resp = call(&app, Method::GET, "/").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(header_value(&resp, ALI), Some("/api/yggdrasil/"));
    assert!(body_text(resp).await.contains("custom-app"));
    let resp = call(&app, Method::GET, "/textures").await;
    assert_eq!(resp.status(), StatusCode::FOUND);
    assert_eq!(header_value(&resp, header::LOCATION), Some("/"));

    let resp = call(&app, Method::GET, "/app/assets/app-abc123.js").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        header_value(&resp, header::CACHE_CONTROL),
        Some("public, max-age=31536000, immutable")
    );
    let etag = header_value(&resp, header::ETAG).unwrap().to_string();
    let revalidate = actix_test::TestRequest::get()
        .uri("/app/assets/app-abc123.js")
        .insert_header((header::IF_NONE_MATCH, etag))
        .to_request();
    assert_eq!(
        actix_test::call_service(&app, revalidate).await.status(),
        StatusCode::NOT_MODIFIED
    );

    let resp = call(&app, Method::GET, "/app/sw.js").await;
    assert_eq!(header_value(&resp, header::CACHE_CONTROL), Some("no-cache"));

    let resp = call(&app, Method::GET, "/static/images/logo.png").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        header_value(&resp, header::CACHE_CONTROL),
        Some("public, max-age=86400")
    );
    assert_eq!(
        call(&app, Method::GET, "/favicon.svg").await.status(),
        StatusCode::OK
    );

    // No per-file fallback into the embedded build.
    let resp = call(&app, Method::GET, "/app/assets/only-in-embedded.js").await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[actix_web::test]
async fn landing_directory_serves_pages_files_and_redirects_unknown_routes_home() {
    let landing = landing_root();
    let site =
        FrontendSite::from_config(&config(None, LandingMode::Dir, Some(landing.path()))).unwrap();
    let app = frontend_app!(site);

    let resp = call(&app, Method::GET, "/").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(header_value(&resp, ALI), Some("/api/yggdrasil/"));
    assert!(body_text(resp).await.contains("custom-landing"));

    let resp = call(&app, Method::GET, "/about").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(body_text(resp).await.contains("about-page"));

    let resp = call(&app, Method::GET, "/robots.txt").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        header_value(&resp, header::CACHE_CONTROL),
        Some("public, max-age=3600")
    );
    assert_eq!(
        header_value(&resp, header::CONTENT_TYPE),
        Some("text/plain; charset=utf-8")
    );

    let resp = call(&app, Method::GET, "/assets/site.css").await;
    assert_eq!(
        header_value(&resp, header::CACHE_CONTROL),
        Some("public, max-age=3600")
    );

    let resp = call(&app, Method::GET, "/nope").await;
    assert_eq!(resp.status(), StatusCode::FOUND);
    assert_eq!(header_value(&resp, header::LOCATION), Some("/"));

    for uri in [
        "/.env",
        "/..%2f.env",
        "/%2e%2e/etc/passwd",
        "/about/../.env",
        "/missing.js",
    ] {
        assert_eq!(
            call(&app, Method::GET, uri).await.status(),
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
}

#[cfg(unix)]
#[actix_web::test]
async fn symlinked_root_is_followed_but_symlinks_cannot_escape_it() {
    let landing = landing_root();
    let outside = TempRoot::new("outside");
    outside.write("secret.txt", "top-secret");
    std::os::unix::fs::symlink(
        outside.path().join("secret.txt"),
        landing.path().join("leak.txt"),
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), landing.path().join("escape")).unwrap();
    let link_parent = TempRoot::new("link");
    let linked_root = link_parent.path().join("site");
    std::os::unix::fs::symlink(landing.path(), &linked_root).unwrap();

    let site =
        FrontendSite::from_config(&config(None, LandingMode::Dir, Some(&linked_root))).unwrap();
    let app = frontend_app!(site);

    let resp = call(&app, Method::GET, "/robots.txt").await;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "symlinked root itself is allowed"
    );
    for uri in ["/leak.txt", "/escape/secret.txt"] {
        let resp = call(&app, Method::GET, uri).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

#[actix_web::test]
async fn disabled_landing_sends_visitors_to_the_app_and_keeps_authlib_header() {
    let site = FrontendSite::from_config(&config(None, LandingMode::Disabled, None)).unwrap();
    let app = frontend_app!(site);
    for method in [Method::GET, Method::HEAD] {
        let resp = call(&app, method, "/").await;
        assert_eq!(resp.status(), StatusCode::FOUND);
        assert_eq!(header_value(&resp, header::LOCATION), Some("/app"));
        assert_eq!(header_value(&resp, ALI), Some("/api/yggdrasil/"));
    }
    let resp = call(&app, Method::GET, "/somewhere").await;
    assert_eq!(header_value(&resp, header::LOCATION), Some("/app"));
    // The app it redirects to answers with the header too, which is what
    // launchers read after following the redirect.
    let resp = call(&app, Method::GET, "/app").await;
    assert_eq!(header_value(&resp, ALI), Some("/api/yggdrasil/"));
}

#[actix_web::test]
async fn redirect_landing_answers_root_with_a_bridge_page_for_launchers() {
    let site = FrontendSite::from_config(&config(None, LandingMode::Redirect, None)).unwrap();
    let app = frontend_app!(site);
    for method in [Method::GET, Method::HEAD] {
        let resp = call(&app, method.clone(), "/").await;
        assert_eq!(resp.status(), StatusCode::OK, "{method}");
        assert_eq!(header_value(&resp, ALI), Some("/api/yggdrasil/"));
    }
    let body = body_text(call(&app, Method::GET, "/").await).await;
    assert!(body.contains("http-equiv=\"refresh\" content=\"0; url=https://mc.example.com/home\""));

    let resp = call(&app, Method::GET, "/about").await;
    assert_eq!(resp.status(), StatusCode::FOUND);
    assert_eq!(
        header_value(&resp, header::LOCATION),
        Some("https://mc.example.com/home")
    );
    assert_eq!(
        call(&app, Method::GET, "/app").await.status(),
        StatusCode::OK
    );
}

#[actix_web::test]
async fn landing_csp_override_applies_to_landing_html_only() {
    let landing = landing_root();
    let mut cfg = config(None, LandingMode::Dir, Some(landing.path()));
    cfg.landing_csp = "default-src 'self' https://fonts.example.com".to_string();
    let site = FrontendSite::from_config(&cfg).unwrap();
    let app = frontend_app!(site);

    let resp = call(&app, Method::GET, "/").await;
    assert_eq!(
        header_value(&resp, "content-security-policy"),
        Some("default-src 'self' https://fonts.example.com")
    );
    let resp = call(&app, Method::GET, "/app").await;
    assert_eq!(
        header_value(&resp, "content-security-policy"),
        Some(FRONTEND_CSP_HEADER)
    );
}

#[test]
fn from_config_rejects_missing_or_incomplete_directories() {
    let missing = std::env::temp_dir().join("asteryggdrasil-frontend-definitely-missing");
    assert!(
        FrontendSite::from_config(&config(Some(&missing), LandingMode::Builtin, None)).is_err()
    );

    let empty = TempRoot::new("empty");
    let error = FrontendSite::from_config(&config(None, LandingMode::Dir, Some(empty.path())))
        .unwrap_err()
        .to_string();
    assert!(error.contains("index.html"), "{error}");
}

#[cfg(unix)]
#[test]
fn from_config_rejects_an_index_symlinked_outside_the_root() {
    let outside = TempRoot::new("outside-index");
    outside.write("index.html", "<html></html>");
    let root = TempRoot::new("linked-index");
    std::os::unix::fs::symlink(
        outside.path().join("index.html"),
        root.path().join("index.html"),
    )
    .unwrap();

    let error = FrontendSite::from_config(&config(Some(root.path()), LandingMode::Builtin, None))
        .unwrap_err()
        .to_string();
    assert!(error.contains("inside the directory"), "{error}");
}

#[test]
fn legacy_override_is_only_adopted_for_app_base_builds() {
    assert!(super::is_app_base_build(
        r#"<script type="module" src="/app/assets/index-abc.js"></script>"#
    ));
    assert!(!super::is_app_base_build(
        r#"<script type="module" src="/assets/index-abc.js"></script>"#
    ));
}

#[actix_web::test]
async fn directory_etags_follow_content_not_size_and_mtime() {
    let landing = landing_root();
    let site =
        FrontendSite::from_config(&config(None, LandingMode::Dir, Some(landing.path()))).unwrap();
    let app = frontend_app!(site);

    let first = call(&app, Method::GET, "/assets/site.css").await;
    let first_etag = header_value(&first, header::ETAG).unwrap().to_string();
    // Same length, different bytes.
    landing.write("assets/site.css", "main{}");
    let second = call(&app, Method::GET, "/assets/site.css").await;
    assert_ne!(
        header_value(&second, header::ETAG),
        Some(first_etag.as_str())
    );
}
