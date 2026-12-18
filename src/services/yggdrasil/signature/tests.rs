use super::*;
use crate::config::yggdrasil::{YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY};
use crate::runtime::test_support::secret_keys;
use aster_forge_crypto::MasterKey;
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::pkcs8::DecodePublicKey;
use rsa::signature::Verifier;

fn policy_with_keys(public_key: &str, private_key: SealedSecret) -> RuntimeYggdrasilPolicy {
    RuntimeYggdrasilPolicy {
        server_name: "AsterYggdrasil".to_string(),
        allow_profile_name_login: true,
        allow_skin_upload: true,
        allow_cape_upload: true,
        enable_profile_key: true,
        enable_mojang_anti_features: true,
        token_ttl_days: crate::config::yggdrasil::LauncherTokenDays::new::<15>(),
        max_active_tokens: aster_forge_auth::sessions::BearerSessions::new::<10>(),
        max_texture_upload_bytes:
            crate::config::yggdrasil::DEFAULT_YGGDRASIL_MAX_TEXTURE_UPLOAD_BYTES,
        max_texture_pixels: crate::config::yggdrasil::DEFAULT_YGGDRASIL_MAX_TEXTURE_PIXELS,
        skin_domains: Vec::new(),
        public_base_urls: Vec::new(),
        texture_public_base_url: None,
        signature_public_key: public_key.to_string(),
        signature_private_key: private_key,
    }
}

fn sealed(keys: &SecretKeys, private_key_pem: &str) -> SealedSecret {
    seal_private_key(keys, private_key_pem)
        .unwrap()
        .parse()
        .unwrap()
}

fn verifies(public_key_pem: &str, value: &str, signature: &str) -> bool {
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

/// A property signed with the sealed key verifies with the public key the metadata publishes.
#[test]
fn a_sealed_key_signs_what_the_published_public_key_verifies() {
    let keys = secret_keys();
    let private_key = generate_private_key_pem(2048).unwrap();
    let public_key = public_key_pem_from_private_key_pem(&private_key).unwrap();
    let policy = policy_with_keys(&format!("  {public_key}  "), sealed(&keys, &private_key));

    let signature = sign_texture_property(&policy, &keys, "payload")
        .unwrap()
        .expect("signature should be present");

    assert_eq!(signature_public_key(&policy), public_key.trim());
    assert!(verifies(
        signature_public_key(&policy),
        "payload",
        &signature
    ));
    assert!(!verifies(
        signature_public_key(&policy),
        "other",
        &signature
    ));
}

#[test]
fn properties_stay_unsigned_without_a_private_key() {
    let policy = policy_with_keys("", SealedSecret::default());
    assert!(
        sign_texture_property(&policy, &secret_keys(), "payload")
            .unwrap()
            .is_none()
    );
}

#[test]
fn another_master_key_refuses_to_sign_naming_it() {
    let private_key = generate_private_key_pem(2048).unwrap();
    let other = SecretKeys::new(MasterKey::generate());
    let policy = policy_with_keys("", sealed(&other, &private_key));

    let error = sign_texture_property(&policy, &secret_keys(), "payload").unwrap_err();

    assert!(matches!(error, AsterError::ConfigError(_)));
    assert!(error.message().contains("secrets.master_key"), "{error}");
}

#[test]
fn a_sealed_value_that_is_no_key_is_a_config_error() {
    let keys = secret_keys();
    let policy = policy_with_keys("", sealed(&keys, "not a pem"));

    let error = sign_texture_property(&policy, &keys, "payload").unwrap_err();

    assert!(matches!(error, AsterError::ConfigError(_)));
    assert!(
        error
            .message()
            .contains("invalid yggdrasil signature private key PEM")
    );
}

#[test]
fn texture_url_uses_first_public_base_url_or_relative_path() {
    let mut policy = policy_with_keys("", SealedSecret::default());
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
    let mut policy = policy_with_keys("", SealedSecret::default());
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

/// A migrated database with the seeded defaults, and its system config store.
async fn seeded_store() -> (SystemConfigStore, DatabaseConnection) {
    let database = crate::runtime::test_support::connect_in_memory().await;
    let store = crate::runtime::test_support::system_config_store(&database.ready);
    crate::services::ops::config::ensure_defaults(&store)
        .await
        .unwrap();
    (store, database.db)
}

async fn store_setting(store: &SystemConfigStore, db: &DatabaseConnection, key: &str, value: &str) {
    aster_forge_db::transaction::with_transaction(db, async |txn| {
        upsert_signature_setting(store, txn, key, value, None).await
    })
    .await
    .unwrap();
}

async fn stored_value(store: &SystemConfigStore, key: &str) -> String {
    store.find(key).await.unwrap().unwrap().value
}

#[tokio::test]
async fn a_missing_key_is_generated_sealed_and_kept() {
    let (store, db) = seeded_store().await;
    let keys = secret_keys();

    assert!(ensure_signature_key(&store, &db, &keys).await.unwrap());
    let stored = stored_value(&store, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()).await;
    assert!(!stored.contains("PRIVATE KEY"), "stored sealed");
    let private_key = open_private_key_pem(&stored, &keys).unwrap();
    assert!(private_key.contains("BEGIN PRIVATE KEY"));
    assert_eq!(
        stored_value(&store, YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()).await,
        public_key_pem_from_private_key_pem(&private_key)
            .unwrap()
            .trim()
    );

    assert!(!ensure_signature_key(&store, &db, &keys).await.unwrap());
    assert_eq!(
        stored_value(&store, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()).await,
        stored,
        "kept byte for byte"
    );
}

#[tokio::test]
async fn a_missing_public_key_is_repaired_from_the_sealed_private_key() {
    let (store, db) = seeded_store().await;
    let keys = secret_keys();
    let private_key = generate_private_key_pem(2048).unwrap();
    let envelope = seal_private_key(&keys, &private_key).unwrap();
    store_setting(
        &store,
        &db,
        YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
        &envelope,
    )
    .await;

    assert!(!ensure_signature_key(&store, &db, &keys).await.unwrap());

    assert_eq!(
        stored_value(&store, YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()).await,
        public_key_pem_from_private_key_pem(&private_key)
            .unwrap()
            .trim()
    );
}

/// Startup with another master key than the stored key was sealed with is refused, naming the
/// key, and changes nothing.
#[tokio::test]
async fn another_master_key_refuses_startup_naming_it() {
    let (store, db) = seeded_store().await;
    let private_key = generate_private_key_pem(2048).unwrap();
    let envelope = seal_private_key(&secret_keys(), &private_key).unwrap();
    store_setting(
        &store,
        &db,
        YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
        &envelope,
    )
    .await;

    let error = ensure_signature_key(&store, &db, &SecretKeys::new(MasterKey::generate()))
        .await
        .unwrap_err();

    assert!(matches!(error, AsterError::ConfigError(_)));
    assert!(error.message().contains("secrets.master_key"), "{error}");
    assert_eq!(
        stored_value(&store, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()).await,
        envelope
    );
}

/// The plaintext PEM an earlier release stored is refused by the setting's check: it is sealed
/// by the upgrade, never written as it is.
#[tokio::test]
async fn a_plaintext_key_is_never_stored() {
    let (store, db) = seeded_store().await;
    let private_key = generate_private_key_pem(2048).unwrap();
    let refused = aster_forge_db::transaction::with_transaction(&db, async |txn| {
        upsert_signature_setting(
            &store,
            txn,
            YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
            &private_key,
            None,
        )
        .await
    })
    .await;
    assert!(refused.is_err());
}

/// MANIFEST §13 on a restored pre-adoption database: after the upgrade the stored key is
/// sealed, startup opens it without touching the published public key, and a property signed
/// with it verifies against that public key.
#[tokio::test]
#[ignore = "needs a restored pre-adoption database: YGG_SEEDED_DATABASE_URL"]
async fn the_seeded_signing_key_still_verifies_after_the_upgrade() {
    let url = std::env::var("YGG_SEEDED_DATABASE_URL").expect("YGG_SEEDED_DATABASE_URL");
    let mut options = sea_orm::ConnectOptions::new(url);
    options.max_connections(1);
    let db = sea_orm::Database::connect(options).await.unwrap();
    let keys = secret_keys();
    let ready =
        aster_yggdrasil_migration::Migrator::run(&db, crate::runtime::clock::system_clock(), &keys)
            .await
            .unwrap();
    let store = crate::runtime::test_support::system_config_store(&ready);
    crate::services::ops::config::ensure_defaults(&store)
        .await
        .unwrap();
    let public_key = stored_value(&store, YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()).await;
    assert!(
        public_key.contains("BEGIN PUBLIC KEY"),
        "the seeded public key"
    );

    // A start with another master key is refused, naming it, and changes nothing.
    let sealed = stored_value(&store, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()).await;
    let refused = ensure_signature_key(&store, &db, &SecretKeys::new(MasterKey::generate()))
        .await
        .unwrap_err();
    assert!(
        refused.message().contains("secrets.master_key"),
        "{refused}"
    );
    assert_eq!(
        stored_value(&store, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()).await,
        sealed
    );

    assert!(!ensure_signature_key(&store, &db, &keys).await.unwrap());
    assert_eq!(
        stored_value(&store, YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()).await,
        public_key,
        "the published key is unchanged"
    );

    let runtime_config =
        crate::config::RuntimeConfig::load_at_startup(store.list_all().await.unwrap()).unwrap();
    let policy = runtime_config.yggdrasil();
    let signature = sign_texture_property(&policy, &keys, "payload")
        .unwrap()
        .expect("the seeded key signs");
    assert!(verifies(&public_key, "payload", &signature));
    db.close().await.unwrap();
}
