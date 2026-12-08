use super::*;
use crate::config::definitions::{
    YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY,
};
use aster_forge_crypto::MasterKey;

/// A fresh RSA private key as PKCS#8 PEM with LF line endings.
fn generate_private_key_pem(bits: usize) -> Result<String> {
    generate_rsa_key(bits)?
        .to_pkcs8_pem(LineEnding::LF)
        .map(|pem| pem.to_string())
        .map_err(|_| AsterError::internal_error("failed to encode the test signature key"))
}

/// Seals a private key PEM (PKCS#8 or PKCS#1) in the form the signature key row stores.
fn seal_private_key_pem(sealer: &SecretSealer, private_key_pem: &str) -> Result<String> {
    seal_private_key(sealer, &parse_private_key_pem(private_key_pem.trim())?)
}

/// The public key PEM matching a private key PEM (PKCS#8 or PKCS#1).
fn public_key_pem_from_private_key_pem(private_key_pem: &str) -> Result<String> {
    public_key_pem(&parse_private_key_pem(private_key_pem.trim())?)
}

fn policy_with_keys(public_key: &str, private_key: &str) -> RuntimeYggdrasilPolicy {
    RuntimeYggdrasilPolicy {
        server_name: "AsterYggdrasil".to_string(),
        allow_profile_name_login: true,
        allow_skin_upload: true,
        allow_cape_upload: true,
        enable_profile_key: true,
        enable_mojang_anti_features: true,
        token_ttl_days: 15,
        max_active_tokens: 10,
        max_texture_upload_bytes:
            crate::config::yggdrasil::DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES,
        max_texture_pixels: crate::config::yggdrasil::DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS,
        skin_domains: Vec::new(),
        public_base_urls: Vec::new(),
        texture_public_base_url: None,
        signature_public_key: public_key.to_string(),
        signature_private_key: private_key.to_string(),
    }
}

#[test]
fn texture_url_uses_first_public_base_url_or_relative_path() {
    let mut policy = policy_with_keys("", "");
    assert_eq!(
        texture_base_url(&policy, "abc"),
        "/api/yggdrasil/textures/abc"
    );
    assert_eq!(
        texture_object_url(&policy, "abc", "ab/abc.png"),
        "/api/yggdrasil/textures/abc"
    );
    let error = required_texture_public_url(&policy, "abc").unwrap_err();
    assert!(matches!(error, AsterError::ConfigError(_)));
    assert!(
        error
            .message()
            .contains("public_site_url or yggdrasil_public_base_url")
    );

    policy.public_base_urls = vec![
        "https://skin.example.test/yggdrasil".to_string(),
        "https://fallback.example.test".to_string(),
    ];

    assert_eq!(
        texture_base_url(&policy, "abc"),
        "https://skin.example.test/yggdrasil/textures/abc"
    );
    assert_eq!(
        texture_object_url(&policy, "abc", "ab/abc.png"),
        "https://skin.example.test/yggdrasil/textures/abc"
    );
    assert_eq!(
        required_texture_public_url(&policy, "abc").unwrap(),
        "https://skin.example.test/yggdrasil/textures/abc"
    );
}

#[test]
fn texture_object_url_prefers_public_storage_base_url_when_configured() {
    let mut policy = policy_with_keys("", "");
    policy.public_base_urls = vec!["https://skin.example.test/yggdrasil".to_string()];
    policy.texture_public_base_url = Some("https://cdn.example.test/textures".to_string());

    assert_eq!(
        texture_object_public_url(&policy, "ab/abc.png").as_deref(),
        Some("https://cdn.example.test/textures/ab/abc.png")
    );
    assert_eq!(
        texture_object_url(&policy, "abc", "ab/abc.png"),
        "https://cdn.example.test/textures/ab/abc.png"
    );
    assert_eq!(
        required_texture_object_public_url(&policy, "abc", "ab/abc.png").unwrap(),
        "https://cdn.example.test/textures/ab/abc.png"
    );
    assert_eq!(
        required_texture_public_url(&policy, "default-skin").unwrap(),
        "https://skin.example.test/yggdrasil/textures/default-skin"
    );
}

/// The key of Forge's frozen Yggdrasil fixture (`secret_sealer_legacy.rs`).
const FROZEN_MASTER_KEY: &str = "3f8a1c9e5b7d2046e1a9c3b5d7f80214365879abcdef0123456789abcdef0a1b";
/// Forge's frozen envelope of the Yggdrasil signature private key, written by
/// the pre-sealer `encrypt_secret` with this product's context and AAD.
const FROZEN_ENVELOPE: &str = "v1:GFBA5WGQD82rMZpo:-fmKvwc389h7AuoxELdSAQDXOemiIKff0XMKKCxeMPXmj4IvFFShsZ7F-4r0ThnOZTV9peuAAEOuWfhCOmJBlekpTKPopyaZs84sC3zG3zNCfuE-oADrYx3krcNX43xkj6B6Lqv9DTLUwtsiXEeMOXPgXjcYBaOt9c8UUYkBcM0c09i-hw";
const FROZEN_PLAINTEXT: &str = "-----BEGIN PRIVATE KEY-----\nMIIJQgIBADANBgkqhkiG9w0BAQEFAASCCSwwggkoAgEAAoICAQDfixtureonly\n-----END PRIVATE KEY-----\n";

fn sealer() -> SecretSealer {
    crate::config::yggdrasil::signature_key_sealer(
        MasterKey::new(crate::config::TEST_SIGNATURE_KEY_SECRET_KEY).unwrap(),
    )
}

fn other_sealer() -> SecretSealer {
    crate::config::yggdrasil::signature_key_sealer(MasterKey::generate())
}

fn verify(public_key_pem: &str, value: &str, signature: &str) -> bool {
    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;
    let public_key = RsaPublicKey::from_public_key_pem(public_key_pem).unwrap();
    let signature = base64::engine::general_purpose::STANDARD
        .decode(signature)
        .unwrap();
    VerifyingKey::<Sha1>::new(public_key)
        .verify(
            value.as_bytes(),
            &Signature::try_from(signature.as_slice()).unwrap(),
        )
        .is_ok()
}

#[test]
fn the_frozen_envelope_opens_under_this_context_and_aad() {
    let sealer =
        crate::config::yggdrasil::signature_key_sealer(MasterKey::new(FROZEN_MASTER_KEY).unwrap());
    let opened = sealer.open(SIGNATURE_KEY_AAD, FROZEN_ENVELOPE).unwrap();
    assert_eq!(opened.plaintext(), FROZEN_PLAINTEXT.as_bytes());
    assert!(!opened.needs_reseal());
}

#[test]
fn a_sealed_key_signs_and_verifies_against_the_derived_public_key() {
    let pem = generate_private_key_pem(2048).unwrap();
    let sealed = seal_private_key_pem(&sealer(), &pem).unwrap();
    assert!(sealed.starts_with("v1:"));
    assert!(!sealed.contains("PRIVATE KEY"));
    let policy = policy_with_keys("fallback", &sealed);

    let public_key = signature_public_key(&policy, &sealer()).unwrap();
    assert_eq!(
        public_key,
        public_key_pem_from_private_key_pem(&pem).unwrap()
    );
    let signature = sign_texture_property(&policy, &sealer(), "payload")
        .unwrap()
        .expect("a stored key signs");
    assert!(verify(&public_key, "payload", &signature));
}

#[test]
fn falls_back_to_configured_public_key_without_private_key() {
    let policy = policy_with_keys("  public-key  ", "");

    assert_eq!(
        signature_public_key(&policy, &sealer()).unwrap(),
        "public-key"
    );
    assert!(
        sign_texture_property(&policy, &sealer(), "payload")
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_key_sealed_under_another_master_key_or_tampered_is_one_redacted_error() {
    let pem = generate_private_key_pem(2048).unwrap();
    let sealed = seal_private_key_pem(&other_sealer(), &pem).unwrap();
    let mut tampered = seal_private_key_pem(&sealer(), &pem).unwrap();
    let last = tampered.pop().unwrap();
    tampered.push(if last == 'A' { 'B' } else { 'A' });
    for stored in [
        sealed.as_str(),
        tampered.as_str(),
        pem.as_str(),
        "not sealed",
    ] {
        let policy = policy_with_keys("", stored);
        let error = sign_texture_property(&policy, &sealer(), "payload").unwrap_err();
        assert!(matches!(error, AsterError::ConfigError(_)));
        assert!(
            error.message().contains("auth.signature_key_secret_key"),
            "{}",
            error.message()
        );
        assert!(!error.message().contains("PRIVATE KEY"));
        assert!(signature_public_key(&policy, &sealer()).is_err());
    }
}

#[test]
fn the_wrong_aad_or_context_cannot_open_a_sealed_key() {
    let pem = generate_private_key_pem(2048).unwrap();
    let sealed = seal_private_key_pem(&sealer(), &pem).unwrap();
    assert!(sealer().open(b"system_config:other_key", &sealed).is_err());
    let other_context = SecretSealer::new(
        aster_forge_crypto::SecretContext::new("asteryggdrasil:other-secret:v1"),
        MasterKey::new(crate::config::TEST_SIGNATURE_KEY_SECRET_KEY).unwrap(),
    );
    assert!(other_context.open(SIGNATURE_KEY_AAD, &sealed).is_err());
}

async fn seeded_database() -> crate::runtime::test_support::TestDatabase {
    let test_db = crate::runtime::test_support::memory_database().await;
    crate::services::ops::config::ensure_defaults(&test_db.stores.system_config)
        .await
        .unwrap();
    test_db
}

async fn stored(test_db: &crate::runtime::test_support::TestDatabase, key: &str) -> String {
    test_db
        .stores
        .system_config
        .find(key)
        .await
        .unwrap()
        .map(|entry| entry.value)
        .unwrap_or_default()
}

/// Writes a raw value into the private key row (the store does not run the
/// admin normalizer), as a row from an earlier release or a tampered one looks.
async fn store_raw_private_key(test_db: &crate::runtime::test_support::TestDatabase, value: &str) {
    test_db
        .stores
        .system_config
        .upsert(aster_forge_config::SystemConfigUpsert {
            key: YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY,
            value,
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn startup_generates_a_sealed_key_when_none_is_stored_and_keeps_it_afterwards() {
    let test_db = seeded_database().await;
    let store = &test_db.stores.system_config;

    let first = ensure_signature_key(&test_db.db, store, &sealer())
        .await
        .unwrap();
    assert_eq!(first, SignatureKeyStartup::Generated);
    let sealed = stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await;
    assert!(sealed.starts_with("v1:"), "the key is stored sealed");
    assert!(!sealed.contains("BEGIN"));
    let public = stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await;
    let policy = policy_with_keys("", &sealed);
    assert_eq!(signature_public_key(&policy, &sealer()).unwrap(), public);

    let second = ensure_signature_key(&test_db.db, store, &sealer())
        .await
        .unwrap();
    assert_eq!(second, SignatureKeyStartup::Kept);
    assert_eq!(
        stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await,
        sealed
    );
    assert_eq!(
        stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await,
        public
    );
}

#[tokio::test]
async fn startup_seals_a_plaintext_key_in_place_keeping_the_key_pair() {
    use rsa::pkcs1::EncodeRsaPrivateKey;
    let pkcs8 = generate_private_key_pem(2048).unwrap();
    let pkcs1 = RsaPrivateKey::from_pkcs8_pem(&pkcs8)
        .unwrap()
        .to_pkcs1_pem(LineEnding::LF)
        .unwrap()
        .to_string();
    for plaintext in [pkcs8.clone(), pkcs1] {
        let test_db = seeded_database().await;
        let store = &test_db.stores.system_config;
        store_raw_private_key(&test_db, &plaintext).await;
        let expected_public = public_key_pem_from_private_key_pem(&plaintext).unwrap();

        let outcome = ensure_signature_key(&test_db.db, store, &sealer())
            .await
            .unwrap();
        assert_eq!(outcome, SignatureKeyStartup::Sealed);
        let sealed = stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await;
        assert!(sealed.starts_with("v1:"));
        let policy = policy_with_keys("", &sealed);
        assert_eq!(
            signature_public_key(&policy, &sealer()).unwrap(),
            expected_public,
            "sealing never changes the key pair"
        );
        assert_eq!(
            stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await,
            expected_public
        );

        // A second boot is a no-op.
        let again = ensure_signature_key(&test_db.db, store, &sealer())
            .await
            .unwrap();
        assert_eq!(again, SignatureKeyStartup::Kept);
        assert_eq!(
            stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await,
            sealed
        );
    }
}

#[tokio::test]
async fn startup_refuses_a_key_it_cannot_open_and_leaves_the_row_untouched() {
    let test_db = seeded_database().await;
    let store = &test_db.stores.system_config;
    ensure_signature_key(&test_db.db, store, &other_sealer())
        .await
        .unwrap();
    let sealed = stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await;
    let public = stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await;

    let error = ensure_signature_key(&test_db.db, store, &sealer())
        .await
        .unwrap_err();
    assert!(
        error
            .message()
            .contains("restore the key it was sealed with")
    );
    assert!(!error.message().contains(&sealed));
    assert_eq!(
        stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await,
        sealed
    );
    assert_eq!(
        stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await,
        public
    );

    store_raw_private_key(&test_db, "garbage").await;
    let error = ensure_signature_key(&test_db.db, store, &sealer())
        .await
        .unwrap_err();
    assert!(matches!(error, AsterError::ConfigError(_)));
    assert_eq!(
        stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await,
        "garbage"
    );
}

#[tokio::test]
async fn startup_replaces_a_blank_row_and_repairs_a_missing_public_key() {
    let test_db = seeded_database().await;
    let store = &test_db.stores.system_config;
    store_raw_private_key(&test_db, "   ").await;
    assert_eq!(
        ensure_signature_key(&test_db.db, store, &sealer())
            .await
            .unwrap(),
        SignatureKeyStartup::Generated
    );
    let sealed = stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await;
    let expected_public = signature_public_key(&policy_with_keys("", &sealed), &sealer()).unwrap();

    store
        .upsert(aster_forge_config::SystemConfigUpsert {
            key: YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY,
            value: "",
            visibility: None,
            sensitivity: None,
            updated_by: None,
        })
        .await
        .unwrap();
    assert_eq!(
        ensure_signature_key(&test_db.db, store, &sealer())
            .await
            .unwrap(),
        SignatureKeyStartup::Kept
    );
    assert_eq!(
        stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await,
        expected_public
    );
}

async fn prepare_rotation(
    test_db: &crate::runtime::test_support::TestDatabase,
) -> SignatureKeyRotation {
    SignatureKeyRotation::prepare_with_bits(&test_db.stores.system_config, &sealer(), 2048)
        .await
        .unwrap()
}

async fn store_rotation(
    test_db: &crate::runtime::test_support::TestDatabase,
    rotation: SignatureKeyRotation,
) -> Result<(SystemConfigEntry, SystemConfigEntry)> {
    let store = &test_db.stores.system_config;
    aster_forge_db::transaction::with_transaction(&test_db.db, async |txn| {
        rotation.store_in(store, txn, 1).await
    })
    .await
}

#[tokio::test]
async fn rotation_stores_a_new_sealed_key_pair_atomically() {
    let test_db = seeded_database().await;
    ensure_signature_key(&test_db.db, &test_db.stores.system_config, &sealer())
        .await
        .unwrap();
    let before = stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await;

    let rotation = prepare_rotation(&test_db).await;
    let (private_saved, public_saved) = store_rotation(&test_db, rotation).await.unwrap();
    assert!(private_saved.value.starts_with("v1:"));
    assert_ne!(public_saved.value, before);
    let policy = policy_with_keys("", &private_saved.value);
    assert_eq!(
        signature_public_key(&policy, &sealer()).unwrap(),
        public_saved.value
    );
}

/// Two rotations prepared against the same stored key: the first to commit wins, the other is
/// refused and changes nothing, and the stored halves belong together.
#[tokio::test]
async fn concurrent_rotations_have_exactly_one_winner() {
    let test_db = seeded_database().await;
    let first = prepare_rotation(&test_db).await;
    let second = prepare_rotation(&test_db).await;

    let (first, second) = tokio::join!(
        store_rotation(&test_db, first),
        store_rotation(&test_db, second),
    );
    let (winner, loser) = match (first, second) {
        (Ok(winner), Err(loser)) | (Err(loser), Ok(winner)) => (winner, loser),
        (first, second) => panic!("exactly one rotation wins: {first:?}, {second:?}"),
    };
    assert!(matches!(loser, AsterError::ValidationError(_)), "{loser}");

    let private_key = stored(&test_db, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY).await;
    let public_key = stored(&test_db, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await;
    assert_eq!(private_key, winner.0.value);
    assert_eq!(public_key, winner.1.value);
    assert_eq!(
        signature_public_key(&policy_with_keys("", &private_key), &sealer()).unwrap(),
        public_key
    );
}

#[test]
fn the_normalizer_accepts_only_sealed_values() {
    use crate::config::yggdrasil::normalize_yggdrasil_config_value;
    let pem = generate_private_key_pem(2048).unwrap();
    let sealed = seal_private_key_pem(&sealer(), &pem).unwrap();
    assert_eq!(
        normalize_yggdrasil_config_value(YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY, &sealed).unwrap(),
        sealed
    );
    for rejected in [pem.as_str(), "", "v1:", "v1:a:", "v2:a:b", "v1:a:b:c"] {
        let error = normalize_yggdrasil_config_value(YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY, rejected)
            .unwrap_err();
        assert!(!error.message().contains("PRIVATE KEY"));
    }
}
