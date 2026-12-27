#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built JSON payloads with known keys."
)]

use super::{
    MailTemplatePayload, format_mail_duration, greeting_name, list_template_variable_groups,
    recipient_display_name, render, validate_template_registry,
};
use crate::config::RuntimeConfig;
use crate::config::mail::MailTemplate;
use crate::config::test_support::entry;
use aster_forge_mail::StoredMailPayload;
use aster_yggdrasil_model::entities::account_profile;
use aster_yggdrasil_model::types::user::{AvatarSource, UserRole};

fn runtime_config() -> RuntimeConfig {
    RuntimeConfig::load_at_startup(Vec::new()).expect("the default settings should load")
}

/// A profile row whose display name is `display_name`, for the greeting-name resolution.
fn profile_of(display_name: Option<&str>) -> account_profile::Model {
    account_profile::Model {
        id: 7,
        role: UserRole::User,
        display_name: display_name.map(str::to_owned),
        avatar_source: AvatarSource::None,
        avatar_key: None,
        avatar_version: 0,
        user_group_id: None,
        created_at: chrono::DateTime::UNIX_EPOCH,
        updated_at: chrono::DateTime::UNIX_EPOCH,
    }
}

#[test]
fn recipient_display_name_prefers_a_set_profile_display_name() {
    assert_eq!(
        recipient_display_name(Some(&profile_of(Some("Alice"))), "alicex"),
        "Alice"
    );
    // Absent row, absent name, blank and whitespace-only names: the username.
    assert_eq!(recipient_display_name(None, "alicex"), "alicex");
    assert_eq!(
        recipient_display_name(Some(&profile_of(None)), "alicex"),
        "alicex"
    );
    assert_eq!(
        recipient_display_name(Some(&profile_of(Some(""))), "alicex"),
        "alicex"
    );
    assert_eq!(
        recipient_display_name(Some(&profile_of(Some("   \t"))), "alicex"),
        "alicex"
    );
    // A surrounding blank is trimmed; unicode and interior blanks are kept.
    assert_eq!(
        recipient_display_name(Some(&profile_of(Some("  Alice "))), "alicex"),
        "Alice"
    );
    assert_eq!(
        recipient_display_name(Some(&profile_of(Some("阿薇·O'Brien"))), "alicex"),
        "阿薇·O'Brien"
    );
}

#[test]
fn greeting_name_falls_back_like_the_composition_helper() {
    assert_eq!(greeting_name(Some("Alice"), "alicex"), "Alice");
    assert_eq!(greeting_name(Some("  "), "alicex"), "alicex");
    assert_eq!(greeting_name(Some(""), "alicex"), "alicex");
    assert_eq!(greeting_name(None, "alicex"), "alicex");
}

#[test]
fn render_password_reset_mails_the_stored_link_whole() {
    let runtime_config = runtime_config();
    let link = "https://skins.example.org/app/reset-password#token=secret-123";
    let payload = MailTemplatePayload::password_reset("steve", "steve", link, "Skins");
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
    let payload =
        MailTemplatePayload::sign_in_method_added("steve", "steve", "A&B", "<x>", "Skins");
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
    let payload = MailTemplatePayload::register_activation("A&B", "A&B", link, "Drive & Files");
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
    let payload = MailTemplatePayload::login_email_code(
        "Alice",
        "Alice",
        "12345678",
        "Drive & Files",
        "5 minutes",
    );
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

/// One greeting payload per template that greets: a display name apart from the username.
fn greeting_payloads() -> Vec<(MailTemplate, MailTemplatePayload)> {
    vec![
        (
            MailTemplate::RegisterActivation,
            MailTemplatePayload::register_activation(
                "Alice",
                "steve",
                "https://skins.example.org/app/activate#t",
                "Skins",
            ),
        ),
        (
            MailTemplate::ContactChangeConfirmation,
            MailTemplatePayload::contact_change_confirmation(
                "Alice",
                "steve",
                "https://skins.example.org/app/confirm-email#t",
                "Skins",
            ),
        ),
        (
            MailTemplate::PasswordReset,
            MailTemplatePayload::password_reset(
                "Alice",
                "steve",
                "https://skins.example.org/app/reset-password#t",
                "Skins",
            ),
        ),
        (
            MailTemplate::PasswordResetNotice,
            MailTemplatePayload::password_reset_notice("Alice", "steve", "Skins"),
        ),
        (
            MailTemplate::ContactChangeNotice,
            MailTemplatePayload::contact_change_notice(
                "Alice",
                "steve",
                "old@example.test",
                "new@example.test",
                "Skins",
            ),
        ),
        (
            MailTemplate::LoginEmailCode,
            MailTemplatePayload::login_email_code(
                "Alice",
                "steve",
                "123456",
                "Skins",
                "10 minutes",
            ),
        ),
        (
            MailTemplate::SignInMethodAdded,
            MailTemplatePayload::sign_in_method_added("Alice", "steve", "A&B", "octo", "Skins"),
        ),
    ]
}

#[test]
fn every_greeting_template_greets_by_the_display_name() {
    let runtime_config = runtime_config();
    for (template, payload) in greeting_payloads() {
        let stored = payload.to_stored().unwrap();
        let rendered = render(&runtime_config, template, &stored).unwrap();

        assert!(
            rendered.html_body.contains("Hello Alice,"),
            "{}: {}",
            template.code(),
            rendered.html_body
        );
        assert!(
            !rendered.html_body.contains("Hello steve,"),
            "{} greets by the username",
            template.code()
        );
        assert!(
            !rendered.html_body.contains("{{"),
            "{}: {}",
            template.code(),
            rendered.html_body
        );
    }
}

#[test]
fn every_greeting_template_falls_back_to_the_username_for_a_blank_display_name() {
    let runtime_config = runtime_config();
    for (template, payload) in greeting_payloads() {
        let mut value: serde_json::Value =
            serde_json::from_str(payload.to_stored().unwrap().as_ref()).unwrap();
        value["display_name"] = serde_json::json!("   ");
        let stored = StoredMailPayload(value.to_string());
        let decoded = MailTemplatePayload::from_stored(template, &stored).unwrap();

        let rendered = render(&runtime_config, template, &decoded.to_stored().unwrap()).unwrap();

        assert!(
            rendered.html_body.contains("Hello steve,"),
            "{} falls back to the username: {}",
            template.code(),
            rendered.html_body
        );
    }
}

#[test]
fn render_escapes_the_display_name_and_keeps_cr_lf_as_body_text() {
    let runtime_config = runtime_config();
    let payload = MailTemplatePayload::password_reset_notice("A&B\r\n<x>", "steve", "Skins");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::PasswordResetNotice, &stored).unwrap();

    // The greeting stays body text: HTML specials escaped, the CR/LF no raw markup, the text
    // form unescaped (its lines kept, as the text fallback normalizes whitespace). The
    // envelope's To header is lettre-encoded (CR/LF render as spaces).
    assert!(
        rendered.html_body.contains("Hello A&amp;B\r\n&lt;x&gt;,"),
        "{}",
        rendered.html_body
    );
    assert!(!rendered.html_body.contains("<x>"));
    assert!(
        rendered.text_body.contains("Hello A&B"),
        "{}",
        rendered.text_body
    );
    assert!(rendered.text_body.contains("<x>"), "{}", rendered.text_body);
}

#[test]
fn render_keeps_unicode_display_names() {
    let runtime_config = runtime_config();
    let payload =
        MailTemplatePayload::contact_change_confirmation("阿薇·O'Brien", "steve", "u", "Skins");
    let stored = payload.to_stored().unwrap();
    let rendered = render(
        &runtime_config,
        MailTemplate::ContactChangeConfirmation,
        &stored,
    )
    .unwrap();

    assert!(
        rendered.html_body.contains("Hello 阿薇·O&#39;Brien,"),
        "{}",
        rendered.html_body
    );
}

#[test]
fn render_falls_back_to_the_username_for_rows_stored_before_display_name() {
    let runtime_config = runtime_config();
    let payload = MailTemplatePayload::password_reset_notice("Alice", "steve", "Skins");
    let mut value: serde_json::Value =
        serde_json::from_str(payload.to_stored().unwrap().as_ref()).unwrap();
    assert!(
        value
            .as_object_mut()
            .unwrap()
            .remove("display_name")
            .is_some()
    );
    let legacy = StoredMailPayload(value.to_string());

    let decoded = MailTemplatePayload::from_stored(MailTemplate::PasswordResetNotice, &legacy);
    let stored = decoded.unwrap().to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::PasswordResetNotice, &stored).unwrap();

    assert!(
        rendered.html_body.contains("Hello steve,"),
        "{}",
        rendered.html_body
    );
}

#[test]
fn render_register_activation_names_the_display_name_and_the_username() {
    let runtime_config = runtime_config();
    let link = "https://skins.example.org/app/activate#token=secret-123";
    let payload = MailTemplatePayload::register_activation("Alice", "steve", link, "Skins");
    let stored = payload.to_stored().unwrap();
    let rendered = render(&runtime_config, MailTemplate::RegisterActivation, &stored).unwrap();

    assert!(
        rendered.html_body.contains("Hello Alice,"),
        "{}",
        rendered.html_body
    );
    assert!(
        rendered
            .text_body
            .contains("Your username for signing in to Skins is steve."),
        "{}",
        rendered.text_body
    );
}

#[test]
fn greeting_templates_expose_display_name_next_to_username() {
    validate_template_registry().unwrap();
    let groups = list_template_variable_groups().unwrap();
    let greeting_codes = [
        "register_activation",
        "contact_change_confirmation",
        "password_reset",
        "password_reset_notice",
        "contact_change_notice",
        "login_email_code",
        "sign_in_method_added",
    ];
    for code in greeting_codes {
        let group = groups
            .iter()
            .find(|group| group.template_code == code)
            .unwrap_or_else(|| panic!("{code} should be registered"));
        let tokens: Vec<&str> = group
            .variables
            .iter()
            .map(|variable| variable.token.as_str())
            .collect();
        let username_at = tokens
            .iter()
            .position(|token| *token == "{{username}}")
            .unwrap_or_else(|| panic!("{code} should expose username"));
        assert_eq!(
            tokens.get(username_at + 1),
            Some(&"{{display_name}}"),
            "{code}"
        );
    }
}
