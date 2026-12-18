use super::mail_links_available;
use crate::config::RuntimeConfig;
use crate::config::mail::{MAIL_FROM_ADDRESS, MAIL_SMTP_HOST};
use crate::config::site_url::PUBLIC_SITE_URL;
use crate::config::test_support::entry;

fn config(rows: &[(&str, &str)]) -> RuntimeConfig {
    RuntimeConfig::load_at_startup(rows.iter().map(|(key, value)| entry(key, value)).collect())
        .expect("the settings load")
}

#[test]
fn mailed_links_need_mail_delivery_and_a_public_site_url() {
    let host = (MAIL_SMTP_HOST.key(), "smtp.example.com");
    let from = (MAIL_FROM_ADDRESS.key(), "noreply@example.com");
    let site = (PUBLIC_SITE_URL.key(), r#"["https://skins.example.org"]"#);

    assert!(mail_links_available(&config(&[host, from, site])));
    assert!(
        !mail_links_available(&config(&[host, from])),
        "no public site URL for the link"
    );
    assert!(!mail_links_available(&config(&[site])), "no mail delivery");
}
