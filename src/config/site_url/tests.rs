use super::{
    public_app_url, public_app_url_or_path, public_site_url_for_request, public_site_urls,
};
use crate::config::RuntimeConfig;
use crate::config::definitions::PUBLIC_SITE_URL;
use crate::config::test_support::entry;

fn config(origins: &str) -> RuntimeConfig {
    RuntimeConfig::load_at_startup(vec![entry(PUBLIC_SITE_URL.key(), origins)]).unwrap()
}

#[test]
fn origins_are_normalized_and_kept_in_order() {
    let config = config(r#"[" HTTPS://Skins.EXAMPLE.com/ ", "http://localhost:3101"]"#);
    assert_eq!(
        public_site_urls(&config),
        ["https://skins.example.com", "http://localhost:3101"]
    );
}

#[test]
fn app_urls_join_the_first_origin_or_fall_back_to_the_path() {
    let configured = config(r#"["https://skins.example.com"]"#);
    assert_eq!(
        public_app_url(&configured, "/reset?token=1").as_deref(),
        Some("https://skins.example.com/reset?token=1")
    );
    let empty = config("[]");
    assert_eq!(public_app_url_or_path(&empty, "/reset"), "/reset");
}

#[test]
fn the_request_origin_is_chosen_among_the_configured_ones() {
    let config = config(r#"["https://a.example.com", "https://b.example.com"]"#);
    assert_eq!(
        public_site_url_for_request(&config, "https", "b.example.com").as_deref(),
        Some("https://b.example.com")
    );
    assert_eq!(
        public_site_url_for_request(&config, "https", "evil.example.com").as_deref(),
        Some("https://a.example.com")
    );
}

#[test]
fn paths_and_non_http_origins_refuse_startup() {
    for refused in [
        r#"["https://skins.example.com/app"]"#,
        r#"["ftp://skins.example.com"]"#,
        r#"["*"]"#,
        r#""https://skins.example.com""#,
    ] {
        assert!(
            RuntimeConfig::load_at_startup(vec![entry(PUBLIC_SITE_URL.key(), refused)]).is_err(),
            "{refused}"
        );
    }
}
