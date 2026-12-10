use aster_forge_crypto::{CryptoError, MasterKey};

use super::ClientSecretKeys;

#[test]
fn a_sealed_secret_opens_only_for_its_provider() {
    let keys = ClientSecretKeys::new(MasterKey::generate());
    let envelope = keys.seal(1, "client-secret").unwrap();
    assert!(!envelope.contains("client-secret"));
    assert_eq!(
        keys.open(1, &envelope).unwrap().plaintext(),
        b"client-secret"
    );
    assert!(matches!(
        keys.open(2, &envelope),
        Err(CryptoError::SecretEnvelopeAuthentication)
    ));
}

#[test]
fn another_key_opens_nothing_and_a_previous_key_asks_for_a_reseal() {
    let old = MasterKey::generate();
    let envelope = ClientSecretKeys::new(old.clone())
        .seal(1, "client-secret")
        .unwrap();
    let current = ClientSecretKeys::new(MasterKey::generate());
    assert!(matches!(
        current.open(1, &envelope),
        Err(CryptoError::SecretEnvelopeAuthentication)
    ));
    let opened = current.with_previous(old).open(1, &envelope).unwrap();
    assert_eq!(opened.plaintext(), b"client-secret");
    assert!(opened.needs_reseal());
}

#[test]
fn the_keys_never_show_in_debug_output() {
    let key = MasterKey::generate();
    let shown = format!("{:?}", ClientSecretKeys::new(key.clone()));
    assert!(!shown.contains(key.expose_secret()));
}
