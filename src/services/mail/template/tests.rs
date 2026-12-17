use super::{
    MailTemplatePayload, format_mail_duration, list_template_variable_groups, render,
    validate_template_registry,
};
use crate::config::RuntimeConfig;
use crate::config::mail::MailTemplate;
use crate::config::test_support::entry;

fn runtime_config() -> RuntimeConfig {
    RuntimeConfig::load_at_startup(Vec::new()).expect("the default settings should load")
}

#[test]
fn render_password_reset_mails_the_stored_link_whole() {
    let runtime_config = runtime_config();
    let link = "https://skins.example.org/app/reset-password#token=secret-123";
    let payload = MailTemplatePayload::password_reset("steve", link, "Skins");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::PasswordReset, &stored).unwrap();

    assert!(rendered.text_body.contains(link), "{}", rendered.text_body);
}

#[test]
fn render_email_address_in_use_names_no_account() {
    let runtime_config = runtime_config();
    let payload = MailTemplatePayload::email_address_in_use("Skins & Capes");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::EmailAddressInUse, &stored).unwrap();

    assert!(rendered.subject.contains("Skins & Capes"));
    assert!(rendered.html_body.contains("Skins &amp; Capes"));
    assert!(!rendered.html_body.contains("{{"), "{}", rendered.html_body);
}

#[test]
fn render_sign_in_method_added_names_the_provider_and_escapes_html() {
    let payload = MailTemplatePayload::sign_in_method_added("steve", "A&B", "<x>", "Skins");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config(), MailTemplate::SignInMethodAdded, &stored).unwrap();

    assert!(rendered.html_body.contains("A&amp;B") && rendered.html_body.contains("&lt;x&gt;"));
    assert!(rendered.text_body.contains("A&B") && rendered.text_body.contains("<x>"));
    assert!(!rendered.html_body.contains("{{"), "{}", rendered.html_body);
}

#[test]
fn render_register_activation_mails_the_stored_link_and_escapes_html() {
    let runtime_config = runtime_config();
    let link = "https://skins.example.org/app/activate#token=secret-123";
    let payload = MailTemplatePayload::register_activation("A&B", link, "Drive & Files");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::RegisterActivation, &stored).unwrap();

    assert!(rendered.text_body.contains(link), "{}", rendered.text_body);
    assert!(rendered.html_body.starts_with("<!doctype html>"));
    assert!(rendered.html_body.contains("A&amp;B"));
    assert!(rendered.html_body.contains("Drive &amp; Files"));
    assert!(rendered.subject.contains("Drive & Files"));
}

#[test]
fn render_external_auth_email_verification_keeps_forges_link_and_escapes_html() {
    let runtime_config = runtime_config();
    let payload = MailTemplatePayload::external_auth_email_verification(
        "oidc+user@example.com",
        "https://sso.example.com/app/external-auth/confirm-email#token=token-123&pending=pending-1",
        "Acme <SSO>",
        "octo&cat",
        "Drive & Files",
        "30 minutes",
    );
    let stored = payload.to_stored().unwrap();
    let rendered = render(
        &runtime_config,
        MailTemplate::ExternalAuthEmailVerification,
        &stored,
    )
    .unwrap();

    assert!(
        rendered
            .text_body
            .contains("/app/external-auth/confirm-email#token=token-123&pending=pending-1"),
        "{}",
        rendered.text_body
    );
    assert!(rendered.html_body.contains("octo&amp;cat"));
    assert!(rendered.html_body.contains("oidc+user@example.com"));
    assert!(rendered.html_body.contains("Acme &lt;SSO&gt;"));
    assert!(rendered.html_body.contains("Drive &amp; Files"));
    assert!(rendered.html_body.contains("30 minutes"));
    assert!(rendered.subject.contains("Drive & Files"));
    assert!(rendered.text_body.contains("Acme <SSO>"));
}

#[test]
fn external_auth_email_verification_variables_exclude_username() {
    validate_template_registry().unwrap();
    let groups = list_template_variable_groups().unwrap();
    let group = groups
        .iter()
        .find(|group| group.template_code == "external_auth_email_verification")
        .expect("external auth email verification variable group should exist");
    let tokens = group
        .variables
        .iter()
        .map(|variable| variable.token.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        tokens,
        vec![
            "{{email}}",
            "{{verification_url}}",
            "{{provider_name}}",
            "{{external_account}}",
            "{{site_name}}",
            "{{expires_in}}",
        ]
    );
    assert!(!tokens.contains(&"{{username}}"));
}

#[test]
fn render_login_email_code_sets_default_html_lang() {
    let runtime_config = runtime_config();
    let payload =
        MailTemplatePayload::login_email_code("Alice", "12345678", "Drive & Files", "5 minutes");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::LoginEmailCode, &stored).unwrap();

    assert!(rendered.html_body.contains("<html lang=\"en\">"));
    assert!(rendered.html_body.contains("12345678"));
}

#[test]
fn all_mail_template_variable_groups_include_site_name() {
    for group in list_template_variable_groups().unwrap() {
        assert!(
            group
                .variables
                .iter()
                .any(|variable| variable.token == "{{site_name}}"),
            "{} should expose site_name",
            group.template_code
        );
    }
}

#[test]
fn stored_mail_payload_round_trips_with_template_code() {
    let payload = MailTemplatePayload::contact_change_notice(
        "Alice",
        "old@example.com",
        "new@example.com",
        "AsterYggdrasil",
    );
    let stored = payload.to_stored().unwrap();

    let decoded =
        MailTemplatePayload::from_stored(MailTemplate::ContactChangeNotice, &stored).unwrap();

    assert_eq!(decoded, payload);
}

#[test]
fn html_to_text_generates_multiline_fallback() {
    let html =
        "<p>Hello &amp; welcome</p><p><a href=\"https://example.com\">https://example.com</a></p>";

    assert_eq!(
        aster_forge_mail::html_to_text(html),
        "Hello & welcome\nhttps://example.com"
    );
}

#[test]
fn html_to_text_ignores_head_content() {
    let html = "<!doctype html><html><head><title>Ignore me</title><style>.note { color: red; }</style></head><body><p>Hello</p></body></html>";

    assert_eq!(aster_forge_mail::html_to_text(html), "Hello");
}

#[test]
fn render_keeps_existing_full_html_documents() {
    let runtime_config = runtime_config();
    runtime_config.values().apply(entry(
        crate::config::mail::MAIL_TEMPLATE_PASSWORD_RESET_HTML.key(),
        "<!doctype html><html><body><p>Hello {{username}}</p></body></html>",
    ));

    let payload = MailTemplatePayload::password_reset(
        "Alice",
        "https://skins.example.org/app/reset-password#token=secret-123",
        "AsterYggdrasil",
    );
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::PasswordReset, &stored).unwrap();

    assert_eq!(rendered.html_body.matches("<html").count(), 1);
    assert!(rendered.html_body.contains("<p>Hello Alice</p>"));
}

#[test]
fn mail_durations_name_whole_units_and_round_minutes_up() {
    assert_eq!(format_mail_duration(604_800), "7 days");
    assert_eq!(format_mail_duration(86_400), "1 day");
    assert_eq!(format_mail_duration(129_600), "36 hours");
    assert_eq!(format_mail_duration(5_400), "90 minutes");
    assert_eq!(format_mail_duration(61), "2 minutes");
    assert_eq!(format_mail_duration(30), "30 seconds");
    assert_eq!(format_mail_duration(0), "1 second");
}

#[test]
fn render_user_invitation_mails_the_stored_link_and_its_lifetime() {
    let runtime_config = runtime_config();
    let link = "https://skins.example.org/app/invite#token=secret-123";
    let payload =
        MailTemplatePayload::user_invitation("new@example.org", link, "Skins & Capes", "7 days");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::UserInvitation, &stored).unwrap();

    assert!(rendered.text_body.contains(link), "{}", rendered.text_body);
    assert!(
        rendered.text_body.contains("7 days"),
        "{}",
        rendered.text_body
    );
    assert!(rendered.html_body.contains("Skins &amp; Capes"));
}
