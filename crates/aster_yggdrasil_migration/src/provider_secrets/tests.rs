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
fn another_master_key_opens_nothing() {
    let envelope = ClientSecretKeys::new(MasterKey::generate())
        .seal(1, "client-secret")
        .unwrap();
    assert!(matches!(
        ClientSecretKeys::new(MasterKey::generate()).open(1, &envelope),
        Err(CryptoError::SecretEnvelopeAuthentication)
    ));
}

#[test]
fn the_keys_never_show_in_debug_output() {
    let key = MasterKey::generate();
    let shown = format!("{:?}", ClientSecretKeys::new(key.clone()));
    assert!(!shown.contains(key.expose_secret()));
}
