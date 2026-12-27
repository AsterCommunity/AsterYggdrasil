use super::{DEFAULT_MAIL_FROM_NAME, MailTemplate, MailTemplates, build_mail_settings};
use crate::config::mail::{
    MAIL_FROM_ADDRESS, MAIL_FROM_NAME, MAIL_SECURITY, MAIL_SMTP_HOST, MAIL_SMTP_PORT,
};
use crate::config::test_support::snapshot;

#[test]
fn the_mail_settings_have_secure_defaults() {
    let settings = build_mail_settings(&snapshot(&[])).unwrap();
    assert!(!settings.is_configured());
    let settings = settings.sender();
    assert_eq!(settings.security, aster_forge_mail::MailSecurity::Auto);
    assert_eq!(settings.smtp_port, aster_forge_mail::DEFAULT_MAIL_SMTP_PORT);
    assert_eq!(settings.from_name, DEFAULT_MAIL_FROM_NAME.as_str());
}

/// The pre-adoption fixture's SMTP rows (MANIFEST §13) read back unchanged.
#[test]
fn the_pre_adoption_smtp_rows_read_back() {
    let settings = build_mail_settings(&snapshot(&[
        (MAIL_SMTP_HOST.key(), "127.0.0.1"),
        (MAIL_SMTP_PORT.key(), "2601"),
        (MAIL_SECURITY.key(), "false"),
        (MAIL_FROM_ADDRESS.key(), "noreply@example.org"),
        (MAIL_FROM_NAME.key(), "Seed Craft"),
    ]))
    .unwrap();
    let settings = settings.sender();
    assert_eq!(settings.smtp_host, "127.0.0.1");
    assert_eq!(u64::from(settings.smtp_port), 2601);
    assert_eq!(settings.security, aster_forge_mail::MailSecurity::Plaintext);
    assert_eq!(settings.from_address, "noreply@example.org");
    assert_eq!(settings.from_name, "Seed Craft");
}

#[test]
fn every_template_has_a_valid_bundled_default_and_a_distinct_code() {
    let templates = MailTemplates::build(&snapshot(&[])).unwrap();
    let mut codes = std::collections::BTreeSet::new();
    for template in MailTemplate::ALL {
        assert_eq!(
            templates.subject(template),
            template.default_subject().as_str()
        );
        assert_eq!(templates.body(template), template.default_body().as_str());
        assert!(!templates.subject(template).is_empty());
        assert_eq!(MailTemplate::from_code(&template.code()), Some(template));
        assert!(codes.insert(template.code()));
    }
}

#[test]
fn a_stored_subject_replaces_the_default_and_a_multiline_subject_is_refused() {
    let key = MailTemplate::PasswordReset.subject_key().key();
    let templates = MailTemplates::build(&snapshot(&[(key, " Reset it ")])).unwrap();
    assert_eq!(templates.subject(MailTemplate::PasswordReset), "Reset it");
    let error = MailTemplates::build(&snapshot(&[(key, "one\r\nBcc: x@example.org")])).unwrap_err();
    assert_eq!(error.key(), key);
}

/// The password is held sealed: the settings never carry it until the transport opens it, and
/// another master key refuses to open it, naming `secrets.master_key`.
#[test]
fn the_smtp_password_opens_only_with_its_key() {
    use aster_forge_crypto::MasterKey;
    use aster_yggdrasil_migration::secrets::{SealedSecretSubject, SealedSetting, SecretKeys};

    use crate::config::mail::{MAIL_SMTP_PASSWORD, MAIL_SMTP_USERNAME};

    let keys = SecretKeys::new(MasterKey::generate());
    let envelope = keys
        .seal(
            &SealedSecretSubject::Setting(SealedSetting::SmtpPassword),
            "pw",
        )
        .unwrap();
    let settings = build_mail_settings(&snapshot(&[
        (MAIL_SMTP_HOST.key(), "smtp.example.org"),
        (MAIL_FROM_ADDRESS.key(), "noreply@example.org"),
        (MAIL_SMTP_USERNAME.key(), "mailer"),
        (MAIL_SMTP_PASSWORD.key(), &envelope),
    ]))
    .unwrap();
    assert!(settings.is_ready_for_delivery());
    assert!(settings.sender().smtp_password.is_empty());
    assert_eq!(settings.open(&keys).unwrap().smtp_password, "pw");
    let refused = settings
        .open(&SecretKeys::new(MasterKey::generate()))
        .unwrap_err();
    assert!(refused.to_string().contains("secrets.master_key"));

    // A username without a password is not ready, as Forge's rule says.
    let half = build_mail_settings(&snapshot(&[
        (MAIL_SMTP_HOST.key(), "smtp.example.org"),
        (MAIL_FROM_ADDRESS.key(), "noreply@example.org"),
        (MAIL_SMTP_USERNAME.key(), "mailer"),
    ]))
    .unwrap();
    assert!(!half.is_ready_for_delivery());
    assert!(build_mail_settings(&snapshot(&[(MAIL_SMTP_PASSWORD.key(), "plaintext")])).is_err());
}
