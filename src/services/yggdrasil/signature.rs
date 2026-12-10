//! Yggdrasil texture property signing helpers.

use crate::config::definitions::{
    CONFIG_REGISTRY, Product, YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY,
};
use crate::config::yggdrasil::{DEFAULT_YGGDRASIL_API_ROOT, RuntimeYggdrasilPolicy};
use crate::errors::{AsterError, Result};
use aster_forge_config::system::{
    SyncConfigSnapshot, SystemConfigEntry, SystemConfigStore, SystemConfigUpsert,
};
use aster_forge_db::transaction::InTransaction;
use base64::Engine;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::{RsaPrivateKey, RsaPublicKey};
use sea_orm::DatabaseConnection;
use sha1::Sha1;

const SIGNATURE_KEY_BITS: usize = 4096;

/// Public URL a texture can be fetched from by content hash: the configured
/// public base URL when one is set, otherwise the hash-based path under the
/// Yggdrasil API root.
pub fn texture_base_url(policy: &RuntimeYggdrasilPolicy, texture_hash: &str) -> String {
    tracing::debug!(
        texture_hash,
        public_base_url_count = policy.public_base_urls.len(),
        "building yggdrasil texture base url"
    );
    texture_public_url(policy, texture_hash).unwrap_or_else(|| texture_path(texture_hash))
}

/// Best URL for a stored texture object: the dedicated texture public base
/// URL when configured, otherwise the hash-based [`texture_base_url`].
/// Embedded default skins have no storage object and always resolve to the
/// hash-based URL.
pub fn texture_object_url(
    policy: &RuntimeYggdrasilPolicy,
    texture_hash: &str,
    storage_key: &str,
) -> String {
    texture_object_public_url(policy, storage_key)
        .unwrap_or_else(|| texture_base_url(policy, texture_hash))
}

/// Direct object-storage URL for a texture when a dedicated public texture
/// base URL is configured; `None` otherwise (default skins included, since
/// they have no S3 object).
pub fn texture_object_public_url(
    policy: &RuntimeYggdrasilPolicy,
    storage_key: &str,
) -> Option<String> {
    let base_url = policy.texture_public_base_url.as_deref()?;
    // Only uploaded textures have storage keys in S3. Embedded default skins
    // must keep using the hash-based Yggdrasil API URL.
    Some(format!(
        "{base_url}/{}",
        storage_key.trim_start_matches('/')
    ))
}

/// Hash-addressed texture URL under the first configured Yggdrasil public
/// base URL; `None` when no public base URL is configured.
pub fn texture_public_url(policy: &RuntimeYggdrasilPolicy, texture_hash: &str) -> Option<String> {
    if let Some(base_url) = policy.public_base_urls.first() {
        tracing::debug!(
            texture_hash,
            "using configured yggdrasil texture public url"
        );
        return Some(format!("{base_url}/textures/{texture_hash}"));
    }
    tracing::debug!(texture_hash, "no configured yggdrasil texture public url");
    None
}

/// Like [`texture_object_url`], but fails with a configuration error instead
/// of falling back to the API-relative path: used where serving a broken
/// texture URL in signed properties would be worse than failing.
pub fn required_texture_object_public_url(
    policy: &RuntimeYggdrasilPolicy,
    texture_hash: &str,
    storage_key: &str,
) -> Result<String> {
    texture_object_public_url(policy, storage_key)
        .or_else(|| texture_public_url(policy, texture_hash))
        .ok_or_else(|| {
            tracing::debug!(
                texture_hash,
                storage_key,
                "required yggdrasil texture object public url is missing"
            );
            AsterError::config_error(
                "public_site_url, yggdrasil_public_base_url, or yggdrasil_texture_public_base_url must be configured before serving Yggdrasil texture properties",
            )
        })
}

/// Like [`texture_public_url`], but fails with a configuration error naming
/// the missing settings instead of returning `None`.
pub fn required_texture_public_url(
    policy: &RuntimeYggdrasilPolicy,
    texture_hash: &str,
) -> Result<String> {
    texture_public_url(policy, texture_hash).ok_or_else(|| {
        tracing::debug!(
            texture_hash,
            "required yggdrasil texture public url is missing"
        );
        AsterError::config_error(
            "public_site_url or yggdrasil_public_base_url must be configured before serving Yggdrasil texture properties",
        )
    })
}

fn texture_path(texture_hash: &str) -> String {
    format!("{DEFAULT_YGGDRASIL_API_ROOT}/textures/{texture_hash}")
}

/// Effective signature public key (PEM) published in the Yggdrasil metadata:
/// derived from the configured private key when one is set, otherwise the
/// configured public key value.
pub fn signature_public_key(policy: &RuntimeYggdrasilPolicy) -> Result<String> {
    if let Some(private_key) = configured_private_key(policy)? {
        tracing::debug!("deriving yggdrasil signature public key from private key");
        return public_key_pem(&private_key);
    }
    tracing::debug!("using configured yggdrasil signature public key");
    Ok(policy.signature_public_key.trim().to_string())
}

/// Signs a `textures` property value with RSA-SHA1 (PKCS#1 v1.5) and returns
/// the base64 signature, matching the Mojang/authlib-injector signature
/// scheme clients verify against the published public key. `None` when no
/// private key is configured, in which case properties stay unsigned.
pub fn sign_texture_property(
    policy: &RuntimeYggdrasilPolicy,
    value: &str,
) -> Result<Option<String>> {
    let Some(private_key) = configured_private_key(policy)? else {
        tracing::debug!(
            "skipping yggdrasil texture property signature because no private key is configured"
        );
        return Ok(None);
    };
    tracing::debug!(
        value_len = value.len(),
        "signing yggdrasil texture property"
    );
    let signing_key = SigningKey::<Sha1>::new(private_key);
    let signature = signing_key.sign(value.as_bytes());
    Ok(Some(
        base64::engine::general_purpose::STANDARD.encode(signature.to_bytes()),
    ))
}

/// Loads the persistent signature private key from system config, deriving
/// and syncing its public key; when none exists, generates a 4096-bit RSA
/// key pair and stores the private key PEM. Returns `Some` only for a newly
/// generated key. Called from startup so a signature key always exists
/// before the server starts answering protocol requests.
///
/// Key generation is serialized on the key's own config row (which startup
/// config seeding always creates, empty): two concurrent first boots must
/// not each mint a different RSA key and have the second upsert overwrite
/// the first — the overwritten key's runtime copy and signed artifacts
/// would then mismatch the published public key. The row lock requires the
/// check-and-generate to run inside one transaction.
pub async fn ensure_signature_key(
    store: &SystemConfigStore,
    db: &DatabaseConnection,
) -> Result<Option<String>> {
    tracing::debug!("ensuring persistent yggdrasil signature key");
    aster_forge_db::transaction::with_transaction(db, async |txn| {
        let existing = store
            .lock_key_in(txn, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key())
            .await?
            .into_row();
        if !existing.value.trim().is_empty() {
            sync_public_key_config(store, txn, existing.value.trim(), None).await?;
            tracing::debug!("persistent yggdrasil signature key already exists");
            return Ok(None);
        }

        let private_key = generate_private_key_pem(SIGNATURE_KEY_BITS)?;
        let saved = upsert_signature_setting(
            store,
            txn,
            YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
            &private_key,
            None,
        )
        .await?;
        sync_public_key_config(store, txn, &private_key, None).await?;
        tracing::info!("generated persistent Yggdrasil signature key");
        Ok(Some(saved.value))
    })
    .await
}

/// Generates an RSA private key of the given size and returns it as
/// PKCS#8 PEM with LF line endings.
pub fn generate_private_key_pem(bits: usize) -> Result<String> {
    tracing::debug!(bits, "generating yggdrasil signature private key");
    let mut rng = rand::rng();
    let private_key = RsaPrivateKey::new(&mut rng, bits).map_err(|error| {
        AsterError::internal_error(format!(
            "failed to generate yggdrasil signature key: {error}"
        ))
    })?;
    private_key
        .to_pkcs8_pem(LineEnding::LF)
        .map(|pem| pem.to_string())
        .map_err(|error| {
            AsterError::internal_error(format!(
                "failed to encode yggdrasil signature private key: {error}"
            ))
        })
}

/// Derives the matching public key PEM from a private key PEM (PKCS#8 or
/// PKCS#1 accepted).
pub fn public_key_pem_from_private_key_pem(private_key_pem: &str) -> Result<String> {
    tracing::debug!("deriving yggdrasil public key pem from private key pem");
    let private_key = parse_private_key_pem(private_key_pem.trim())?;
    public_key_pem(&private_key)
}

/// Keeps the stored signature public key config in sync with a private key:
/// derives the public key and upserts it when it differs from the stored
/// value. Returns the public key PEM.
pub async fn sync_public_key_config(
    store: &SystemConfigStore,
    txn: &impl InTransaction,
    private_key_pem: &str,
    updated_by: Option<i64>,
) -> Result<String> {
    tracing::debug!(updated_by, "syncing yggdrasil signature public key config");
    let public_key = public_key_pem_from_private_key_pem(private_key_pem)?;
    let existing = store
        .find_in(txn, YGGDRASIL_SIGNATURE_PUBLIC_KEY.key())
        .await?;
    if existing
        .as_ref()
        .is_some_and(|config| config.value.trim() == public_key.trim())
    {
        tracing::debug!("yggdrasil signature public key config already matches private key");
        return Ok(public_key);
    }
    upsert_signature_setting(
        store,
        txn,
        YGGDRASIL_SIGNATURE_PUBLIC_KEY.key(),
        &public_key,
        updated_by,
    )
    .await?;
    tracing::debug!("yggdrasil signature public key config synced");
    Ok(public_key)
}

/// Writes one signature setting in `txn`, checked by the registry against the rows `txn` sees.
async fn upsert_signature_setting(
    store: &SystemConfigStore,
    txn: &impl InTransaction,
    key: &str,
    value: &str,
    updated_by: Option<i64>,
) -> Result<SystemConfigEntry> {
    let lookup = SyncConfigSnapshot::<Product>::from_configs(store.list_all_in(txn).await?);
    Ok(store
        .upsert_in(
            txn,
            SystemConfigUpsert {
                value: CONFIG_REGISTRY.storage_value(&lookup, key, value)?,
                visibility: None,
                sensitivity: None,
                updated_by,
            },
        )
        .await?)
}

fn configured_private_key(policy: &RuntimeYggdrasilPolicy) -> Result<Option<RsaPrivateKey>> {
    let pem = policy.signature_private_key.trim();
    if pem.is_empty() {
        return Ok(None);
    }
    tracing::debug!("parsing configured yggdrasil signature private key");
    parse_private_key_pem(pem).map(Some)
}

fn parse_private_key_pem(pem: &str) -> Result<RsaPrivateKey> {
    RsaPrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| RsaPrivateKey::from_pkcs1_pem(pem))
        .map_err(|error| {
            AsterError::config_error(format!(
                "invalid yggdrasil signature private key PEM: {error}"
            ))
        })
}

fn public_key_pem(private_key: &RsaPrivateKey) -> Result<String> {
    tracing::debug!("encoding yggdrasil signature public key pem");
    let public_key = RsaPublicKey::from(private_key);
    public_key
        .to_public_key_pem(LineEnding::LF)
        .map(|pem| pem.to_string())
        .map_err(|error| {
            AsterError::config_error(format!(
                "failed to derive yggdrasil signature public key: {error}"
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::definitions::{
        YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY,
    };
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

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
    fn derives_public_key_from_configured_private_key() {
        let private_key = generate_private_key_pem(2048).unwrap();
        let policy = policy_with_keys("fallback", &private_key);

        let public_key = signature_public_key(&policy).unwrap();

        assert!(public_key.contains("BEGIN PUBLIC KEY"));
        assert_ne!(public_key, "fallback");
    }

    #[test]
    fn signs_texture_property_when_private_key_exists() {
        let private_key = generate_private_key_pem(2048).unwrap();
        let policy = policy_with_keys("", &private_key);

        let signature = sign_texture_property(&policy, "payload")
            .unwrap()
            .expect("signature should be present");

        assert!(!signature.is_empty());
    }

    #[test]
    fn falls_back_to_configured_public_key_without_private_key() {
        let policy = policy_with_keys("  public-key  ", "");

        assert_eq!(signature_public_key(&policy).unwrap(), "public-key");
        assert!(sign_texture_property(&policy, "payload").unwrap().is_none());
    }

    #[test]
    fn invalid_private_key_returns_config_error() {
        let policy = policy_with_keys("", "not a pem");

        let error = sign_texture_property(&policy, "payload").unwrap_err();

        assert!(matches!(error, AsterError::ConfigError(_)));
        assert!(
            error
                .message()
                .contains("invalid yggdrasil signature private key PEM")
        );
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

    #[tokio::test]
    async fn ensure_signature_key_generates_when_missing_and_keeps_existing_value() {
        let db = crate::db::connection::open_test_writer(&aster_forge_db::DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        aster_yggdrasil_migration::Migrator::run(
            &db,
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::client_secret_keys(),
        )
        .await
        .unwrap();
        crate::services::ops::config::ensure_defaults(&db)
            .await
            .unwrap();

        let generated = ensure_signature_key(&db)
            .await
            .unwrap()
            .expect("missing key should be generated");
        assert!(generated.contains("BEGIN PRIVATE KEY"));
        let second = ensure_signature_key(&db).await.unwrap();
        assert!(second.is_none());

        let stored = aster_forge_db::system_config::Entity::find()
            .filter(
                aster_forge_db::system_config::Column::Key
                    .eq(YGGDRASIL_SIGNATURE_PRIVATE_KEY.key()),
            )
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.value, generated);
        let public = aster_forge_db::system_config::Entity::find()
            .filter(
                aster_forge_db::system_config::Column::Key.eq(YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()),
            )
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert!(public.value.contains("BEGIN PUBLIC KEY"));
    }

    #[tokio::test]
    async fn ensure_signature_key_replaces_blank_default_value() {
        let db = crate::db::connection::open_test_writer(&aster_forge_db::DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        aster_yggdrasil_migration::Migrator::run(
            &db,
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::client_secret_keys(),
        )
        .await
        .unwrap();
        crate::services::ops::config::ensure_defaults(&db)
            .await
            .unwrap();
        crate::db::repository::system_config_repo::upsert_with_options(
            &db,
            YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
            "   ",
            None,
            None,
        )
        .await
        .unwrap();

        let generated = ensure_signature_key(&db)
            .await
            .unwrap()
            .expect("blank key should be replaced");

        assert!(generated.contains("BEGIN PRIVATE KEY"));
        let public = aster_forge_db::system_config::Entity::find()
            .filter(
                aster_forge_db::system_config::Column::Key.eq(YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()),
            )
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert!(public.value.contains("BEGIN PUBLIC KEY"));
    }

    #[tokio::test]
    async fn ensure_signature_key_repairs_missing_public_key_for_existing_private_key() {
        let db = crate::db::connection::open_test_writer(&aster_forge_db::DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        })
        .await
        .unwrap();
        aster_yggdrasil_migration::Migrator::run(
            &db,
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::client_secret_keys(),
        )
        .await
        .unwrap();
        crate::services::ops::config::ensure_defaults(&db)
            .await
            .unwrap();
        let private_key = generate_private_key_pem(2048).unwrap();
        crate::db::repository::system_config_repo::upsert_with_options(
            &db,
            YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
            &private_key,
            None,
            None,
        )
        .await
        .unwrap();

        let generated = ensure_signature_key(&db).await.unwrap();

        assert!(generated.is_none());
        let public = aster_forge_db::system_config::Entity::find()
            .filter(
                aster_forge_db::system_config::Column::Key.eq(YGGDRASIL_SIGNATURE_PUBLIC_KEY.key()),
            )
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            public.value,
            public_key_pem_from_private_key_pem(&private_key).unwrap()
        );
    }
}
