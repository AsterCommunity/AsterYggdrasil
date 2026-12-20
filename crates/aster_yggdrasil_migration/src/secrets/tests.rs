use aster_forge_crypto::MasterKey;

use super::{OpenSecretError, SealedSecretSubject, SealedSetting, SecretKeys};

const PROVIDER_1: SealedSecretSubject =
    SealedSecretSubject::ProviderClientSecret { provider_id: 1 };
const PROVIDER_2: SealedSecretSubject =
    SealedSecretSubject::ProviderClientSecret { provider_id: 2 };
const SMTP: SealedSecretSubject = SealedSecretSubject::Setting(SealedSetting::SmtpPassword);
const SIGNING: SealedSecretSubject =
    SealedSecretSubject::Setting(SealedSetting::SignaturePrivateKey);

#[test]
fn a_sealed_secret_opens_only_as_its_subject() {
    let keys = SecretKeys::new(MasterKey::generate());
    let envelope = keys.seal(&PROVIDER_1, "client-secret").unwrap();
    assert!(!envelope.contains("client-secret"));
    assert_eq!(keys.open(&PROVIDER_1, &envelope).unwrap(), "client-secret");
    for other in [PROVIDER_2, SMTP, SIGNING] {
        assert!(
            matches!(
                keys.open(&other, &envelope),
                Err(OpenSecretError::WrongMasterKey { subject }) if subject == other
            ),
            "{other}"
        );
    }
    let password = keys.seal(&SMTP, "smtp-password").unwrap();
    assert_eq!(keys.open(&SMTP, &password).unwrap(), "smtp-password");
    assert!(keys.open(&SIGNING, &password).is_err());
}

#[test]
fn another_master_key_opens_nothing_and_names_the_key() {
    let envelope = SecretKeys::new(MasterKey::generate())
        .seal(&SIGNING, "-----BEGIN PRIVATE KEY-----")
        .unwrap();
    let error = SecretKeys::new(MasterKey::generate())
        .open(&SIGNING, &envelope)
        .unwrap_err();
    assert_eq!(error.subject(), &SIGNING);
    let message = error.to_string();
    assert!(message.contains("secrets.master_key"), "{message}");
    assert!(
        message.contains("yggdrasil_signature_private_key"),
        "{message}"
    );
}

#[test]
fn a_malformed_envelope_is_unreadable() {
    let keys = SecretKeys::new(MasterKey::generate());
    assert!(matches!(
        keys.open(&SMTP, "a plaintext password"),
        Err(OpenSecretError::Unreadable { subject: SMTP, .. })
    ));
}

#[test]
fn every_subject_round_trips_through_its_staging_key() {
    for subject in [PROVIDER_1, PROVIDER_2, SMTP, SIGNING] {
        let (purpose, staged) = subject.staged_key();
        assert_eq!(
            SealedSecretSubject::from_staged_key(purpose, &staged),
            Some(subject)
        );
    }
    assert_eq!(
        SealedSecretSubject::from_staged_key("setting", "mail_smtp_host"),
        None
    );
    assert_eq!(SealedSecretSubject::from_staged_key("other", "1"), None);
}

#[test]
fn the_keys_never_show_in_debug_output() {
    let key = MasterKey::generate();
    let shown = format!("{:?}", SecretKeys::new(key.clone()));
    assert!(!shown.contains(key.expose_secret()));
}
