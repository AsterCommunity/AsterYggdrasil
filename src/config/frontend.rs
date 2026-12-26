//! Static `[frontend]` section: where the web app and the public landing page
//! are served from.
//!
//! The site is split by the first request path segment: `/app/**` belongs to
//! the player/admin app, every other non-API path belongs to the landing page.
//! Each side can be replaced by a deployment-provided directory without
//! recompiling; the landing side can also be switched off or pointed at an
//! external site. This file also owns the app URL helpers the backend uses
//! when it generates links into the frontend (emails, redirects, metadata).

use serde::{Deserialize, Serialize};

/// URL prefix the embedded app is mounted under. Every link the backend
/// generates into the app must be built with [`app_path`].
pub const APP_BASE_PATH: &str = "/app";

/// Legacy override directory, resolved against the process working directory.
/// Deprecated: honoured for one release when `frontend.app_dir` is unset.
// TODO(1.0): remove the `./frontend-override` directory support; remove when v0.1.0-beta.4 ships
// (v0.1.0-beta.3 is the first release with `frontend.app_dir` and still honours this directory
// once, with a deprecation warning pointing at the replacement).
pub const LEGACY_FRONTEND_OVERRIDE_DIR: &str = "./frontend-override";

/// Builds an app URL path from a route relative to the app root, e.g.
/// `app_path("/login")` → `/app/login`, `app_path("/")` → `/app`.
pub fn app_path(route: &str) -> String {
    let trimmed = route.trim_start_matches('/');
    if trimmed.is_empty() {
        APP_BASE_PATH.to_string()
    } else {
        format!("{APP_BASE_PATH}/{trimmed}")
    }
}

/// How the landing side of the site (`/` and every non-`/app` path) is served.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LandingMode {
    /// `/` serves the app shell, which renders the built-in public home page.
    #[default]
    Builtin,
    /// Serve a deployment-provided static site from `frontend.landing_dir`.
    Dir,
    /// No landing page: `/` and other landing paths send visitors to the app.
    Disabled,
    /// The landing page lives on another site at `frontend.landing_redirect_url`.
    Redirect,
}

/// `[frontend]` section of the static configuration.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FrontendConfig {
    /// Directory replacing the embedded app (`/app/**`). Empty uses the
    /// embedded build. Relative paths resolve against the config file's
    /// directory. The build must use `/app/` as its public base path.
    pub app_dir: String,
    /// How the landing side is served.
    pub landing_mode: LandingMode,
    /// Static site directory served when `landing_mode = "dir"`.
    pub landing_dir: String,
    /// Absolute `http(s)` URL used when `landing_mode = "redirect"`.
    pub landing_redirect_url: String,
    /// `Content-Security-Policy` header for a landing directory or the
    /// redirect bridge page. Empty keeps the built-in policy; rejected in the
    /// other modes, where `/` is the app's own page.
    pub landing_csp: String,
}

impl aster_forge_config::ValidatableConfig for FrontendConfig {
    fn validate(&self) -> aster_forge_config::Result<()> {
        use aster_forge_config::{ConfigCoreError, ConfigSettingProblem};
        let refuse = |field, problem| Err(ConfigCoreError::InvalidSetting { field, problem });
        match self.landing_mode {
            LandingMode::Dir if self.landing_dir.trim().is_empty() => {
                return refuse(
                    "frontend.landing_dir",
                    ConfigSettingProblem::Requires {
                        setting: "frontend.landing_mode = \"dir\"",
                    },
                );
            }
            LandingMode::Redirect => {
                let is_http_url =
                    url::Url::parse(self.landing_redirect_url.trim()).is_ok_and(|url| {
                        matches!(url.scheme(), "http" | "https") && url.host().is_some()
                    });
                if !is_http_url {
                    // An absolute http(s) URL is required.
                    return refuse(
                        "frontend.landing_redirect_url",
                        ConfigSettingProblem::Invalid,
                    );
                }
            }
            LandingMode::Dir | LandingMode::Builtin | LandingMode::Disabled => {}
        }
        // The built-in landing is the app's own page and `disabled` serves no
        // landing HTML; the app's CSP is never relaxed, so a landing CSP only
        // makes sense for a landing directory or the redirect bridge page.
        if !self.landing_csp.trim().is_empty()
            && !matches!(self.landing_mode, LandingMode::Dir | LandingMode::Redirect)
        {
            return refuse("frontend.landing_csp", ConfigSettingProblem::Unsupported);
        }
        if self.landing_csp.chars().any(char::is_control) {
            // A header value is a single line.
            return refuse("frontend.landing_csp", ConfigSettingProblem::Invalid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{FrontendConfig, LandingMode, app_path};
    use aster_forge_config::ValidatableConfig as _;

    #[test]
    fn app_path_prefixes_routes_with_app_base() {
        assert_eq!(app_path("/"), "/app");
        assert_eq!(app_path(""), "/app");
        assert_eq!(app_path("/login"), "/app/login");
        assert_eq!(
            app_path("/reset-password?token=a"),
            "/app/reset-password?token=a"
        );
        assert_eq!(app_path("invite/x"), "/app/invite/x");
    }

    #[test]
    fn defaults_use_builtin_landing_and_embedded_app() {
        let config = FrontendConfig::default();
        assert_eq!(config.landing_mode, LandingMode::Builtin);
        assert!(config.app_dir.is_empty());
        config.validate().expect("defaults validate");
    }

    #[test]
    fn parses_landing_modes_from_toml() {
        let config: FrontendConfig =
            toml::from_str("landing_mode = \"dir\"\nlanding_dir = \"site\"\n").unwrap();
        assert_eq!(config.landing_mode, LandingMode::Dir);
        config.validate().unwrap();
        let config: FrontendConfig = toml::from_str("landing_mode = \"disabled\"\n").unwrap();
        assert_eq!(config.landing_mode, LandingMode::Disabled);
        assert!(toml::from_str::<FrontendConfig>("landing_mode = \"spa\"\n").is_err());
    }

    #[test]
    fn rejects_incomplete_or_unsafe_landing_settings() {
        let dir_without_path = FrontendConfig {
            landing_mode: LandingMode::Dir,
            ..FrontendConfig::default()
        };
        assert!(dir_without_path.validate().is_err());

        for url in ["", "/relative", "ftp://example.com", "javascript:alert(1)"] {
            let config = FrontendConfig {
                landing_mode: LandingMode::Redirect,
                landing_redirect_url: url.to_string(),
                ..FrontendConfig::default()
            };
            assert!(config.validate().is_err(), "{url} must be rejected");
        }
        let redirect = FrontendConfig {
            landing_mode: LandingMode::Redirect,
            landing_redirect_url: "https://mc.example.com/".to_string(),
            ..FrontendConfig::default()
        };
        redirect.validate().unwrap();

        let csp = FrontendConfig {
            landing_mode: LandingMode::Dir,
            landing_dir: "site".to_string(),
            landing_csp: "default-src 'self'\r\nX-Evil: 1".to_string(),
            ..FrontendConfig::default()
        };
        assert!(csp.validate().is_err());

        // The built-in landing is the app page, whose CSP is never relaxed.
        let builtin_csp = FrontendConfig {
            landing_csp: "default-src *".to_string(),
            ..FrontendConfig::default()
        };
        assert!(builtin_csp.validate().is_err());
    }
}
