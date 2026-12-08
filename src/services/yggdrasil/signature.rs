//! Yggdrasil texture property signing helpers.

use crate::config::yggdrasil::{
    DEFAULT_YGGDRASIL_API_ROOT, RuntimeYggdrasilPolicy, SIGNATURE_KEY_AAD,
    YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY,
};
use crate::errors::{AsterError, Result};
use aster_forge_config::{
    SystemConfigEntry, SystemConfigStore, SystemConfigStoreError, SystemConfigUpsert,
};
use aster_forge_crypto::SecretSealer;
use aster_forge_db::transaction::InTransaction;
use base64::Engine;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::{RsaPrivateKey, RsaPublicKey};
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

/// The leading line of a plaintext PEM, which only rows written before the
/// key was sealed at rest hold.
const PEM_PREFIX: &str = "-----BEGIN";

/// Effective signature public key (PEM) published in the Yggdrasil metadata:
/// derived from the stored private key when one is set, otherwise the
/// configured public key value.
pub fn signature_public_key(
    policy: &RuntimeYggdrasilPolicy,
    sealer: &SecretSealer,
) -> Result<String> {
    if let Some(private_key) = configured_private_key(policy, sealer)? {
        tracing::debug!("deriving yggdrasil signature public key from private key");
        return public_key_pem(&private_key);
    }
    tracing::debug!("using configured yggdrasil signature public key");
    Ok(policy.signature_public_key.trim().to_string())
}

/// Signs a `textures` property value with RSA-SHA1 (PKCS#1 v1.5) and returns
/// the base64 signature, matching the Mojang/authlib-injector signature
/// scheme clients verify against the published public key. `None` when no
/// private key is stored, in which case properties stay unsigned.
pub fn sign_texture_property(
    policy: &RuntimeYggdrasilPolicy,
    sealer: &SecretSealer,
    value: &str,
) -> Result<Option<String>> {
    let Some(private_key) = configured_private_key(policy, sealer)? else {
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

/// What startup found in the signature private key row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureKeyStartup {
    /// A sealed key was already stored and opened; only the derived public
    /// key row may have been written.
    Kept,
    /// A plaintext PEM from an earlier release was sealed in place: the same
    /// key pair, so earlier signatures still verify.
    Sealed,
    /// No key was stored; a new key pair was generated and sealed.
    Generated,
}

/// Makes sure a sealed signature private key is stored and its public key
/// row matches it. Runs at startup under the key row's lock, in one
/// transaction:
///
/// - empty or missing: generates a 4096-bit RSA key pair and stores it sealed;
/// - a plaintext PEM (an earlier release): seals the same key in place, never
///   a new one, so signatures already issued keep verifying;
/// - a sealed key: opens it with `sealer` and keeps it.
///
/// A sealed key `sealer` cannot open (a lost, replaced or mistyped
/// `auth.signature_key_secret_key`, or a tampered value) refuses startup and
/// leaves the row untouched: the key pair is never regenerated behind the
/// operator's back. Errors never contain key material.
///
/// The row lock serializes concurrent first boots, so they agree on one key.
pub async fn ensure_signature_key(
    db: &sea_orm::DatabaseConnection,
    store: &SystemConfigStore,
    sealer: &SecretSealer,
) -> Result<SignatureKeyStartup> {
    tracing::debug!("ensuring persistent yggdrasil signature key");
    aster_forge_db::transaction::with_transaction(db, async |txn| {
        let stored = locked_config(store, txn, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY)
            .await?
            .map(|entry| entry.value)
            .unwrap_or_default();
        let stored = stored.trim();
        let (private_key, outcome) = if stored.is_empty() {
            let private_key = generate_rsa_key(SIGNATURE_KEY_BITS)?;
            store_sealed_private_key(store, txn, sealer, &private_key).await?;
            tracing::info!("generated persistent Yggdrasil signature key");
            (private_key, SignatureKeyStartup::Generated)
        } else if stored.starts_with(PEM_PREFIX) {
            let private_key = parse_private_key_pem(stored)?;
            store_sealed_private_key(store, txn, sealer, &private_key).await?;
            tracing::info!("sealed the stored Yggdrasil signature key at rest");
            (private_key, SignatureKeyStartup::Sealed)
        } else {
            (open_private_key(sealer, stored)?, SignatureKeyStartup::Kept)
        };
        sync_public_key_config(store, txn, &private_key).await?;
        Ok(outcome)
    })
    .await
}

/// A new signature key pair, generated and sealed before any transaction (RSA generation takes
/// seconds and must not hold the write lock), and the stored key it replaces.
pub struct SignatureKeyRotation {
    replaces: String,
    sealed_private_key: String,
    public_key: String,
}

impl SignatureKeyRotation {
    /// Generates and seals the key pair that replaces the currently stored one.
    pub async fn prepare(store: &SystemConfigStore, sealer: &SecretSealer) -> Result<Self> {
        Self::prepare_with_bits(store, sealer, SIGNATURE_KEY_BITS).await
    }

    async fn prepare_with_bits(
        store: &SystemConfigStore,
        sealer: &SecretSealer,
        bits: usize,
    ) -> Result<Self> {
        let replaces = store
            .find(YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY)
            .await?
            .map(|entry| entry.value)
            .unwrap_or_default();
        let private_key = generate_rsa_key(bits)?;
        Ok(Self {
            replaces,
            sealed_private_key: seal_private_key(sealer, &private_key)?,
            public_key: public_key_pem(&private_key)?,
        })
    }

    /// Stores both halves in the caller's transaction: the operator's explicit rotation, the
    /// only path that replaces a stored key. Returns the private key row and the public key row.
    ///
    /// # Errors
    /// A validation error, with nothing written, when another rotation replaced the key since
    /// [`Self::prepare`]: of concurrent rotations exactly one wins.
    pub async fn store_in(
        self,
        store: &SystemConfigStore,
        txn: &impl InTransaction,
        updated_by: i64,
    ) -> Result<(SystemConfigEntry, SystemConfigEntry)> {
        let stored = locked_config(store, txn, YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY)
            .await?
            .map(|entry| entry.value)
            .unwrap_or_default();
        if stored != self.replaces {
            return Err(AsterError::validation_error(
                "the yggdrasil signature key was rotated by another request meanwhile",
            ));
        }
        let upsert = |key, value| SystemConfigUpsert {
            key,
            value,
            visibility: None,
            sensitivity: None,
            updated_by: Some(updated_by),
        };
        let private_saved = store
            .upsert_in(
                txn,
                upsert(
                    YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY,
                    &self.sealed_private_key,
                ),
            )
            .await?;
        let public_saved = store
            .upsert_in(
                txn,
                upsert(YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY, &self.public_key),
            )
            .await?;
        Ok((private_saved, public_saved))
    }
}

/// Keeps the stored signature public key row in sync with the private key:
/// upserts the derived public key when it differs from the stored value.
async fn sync_public_key_config(
    store: &SystemConfigStore,
    txn: &impl InTransaction,
    private_key: &RsaPrivateKey,
) -> Result<()> {
    tracing::debug!("syncing yggdrasil signature public key config");
    let public_key = public_key_pem(private_key)?;
    let existing = locked_config(store, txn, YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY).await?;
    if existing
        .as_ref()
        .is_some_and(|config| config.value.trim() == public_key.trim())
    {
        tracing::debug!("yggdrasil signature public key config already matches private key");
        return Ok(());
    }
    store
        .upsert_in(
            txn,
            SystemConfigUpsert {
                key: YGGDRASIL_SIGNATURE_PUBLIC_KEY_KEY,
                value: &public_key,
                visibility: None,
                sensitivity: None,
                updated_by: None,
            },
        )
        .await?;
    tracing::debug!("yggdrasil signature public key config synced");
    Ok(())
}

/// The row of `key` locked in `txn`, or `None` when no row has the key.
async fn locked_config(
    store: &SystemConfigStore,
    txn: &impl InTransaction,
    key: &str,
) -> Result<Option<SystemConfigEntry>> {
    match store.lock_key_in(txn, key).await {
        // No time is read under this lock; the entry is all the caller needs.
        Ok(entry) => Ok(Some(entry.into_row())),
        Err(SystemConfigStoreError::KeyNotFound { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Seals `private_key` and stores it in the signature private key row.
async fn store_sealed_private_key(
    store: &SystemConfigStore,
    txn: &impl InTransaction,
    sealer: &SecretSealer,
    private_key: &RsaPrivateKey,
) -> Result<SystemConfigEntry> {
    let sealed = seal_private_key(sealer, private_key)?;
    Ok(store
        .upsert_in(
            txn,
            SystemConfigUpsert {
                key: YGGDRASIL_SIGNATURE_PRIVATE_KEY_KEY,
                value: &sealed,
                visibility: None,
                sensitivity: None,
                updated_by: None,
            },
        )
        .await?)
}

fn configured_private_key(
    policy: &RuntimeYggdrasilPolicy,
    sealer: &SecretSealer,
) -> Result<Option<RsaPrivateKey>> {
    let sealed = policy.signature_private_key.trim();
    if sealed.is_empty() {
        return Ok(None);
    }
    tracing::debug!("opening configured yggdrasil signature private key");
    open_private_key(sealer, sealed).map(Some)
}

fn seal_private_key(sealer: &SecretSealer, private_key: &RsaPrivateKey) -> Result<String> {
    let pem = private_key.to_pkcs8_pem(LineEnding::LF).map_err(|_| {
        AsterError::internal_error("failed to encode the yggdrasil signature private key")
    })?;
    sealer.seal(SIGNATURE_KEY_AAD, pem.as_bytes()).map_err(|_| {
        AsterError::internal_error("failed to seal the yggdrasil signature private key")
    })
}

/// Opens a sealed private key. Every failure (wrong master key, tampered or
/// malformed value, a plaintext PEM) is one configuration error naming the
/// fix, never the material.
fn open_private_key(sealer: &SecretSealer, sealed: &str) -> Result<RsaPrivateKey> {
    let opened = sealer.open(SIGNATURE_KEY_AAD, sealed).map_err(|_| {
        AsterError::config_error(
            "cannot open the stored yggdrasil signature private key with \
             auth.signature_key_secret_key: restore the key it was sealed with (the value from \
             the config.toml or environment backed up with this database); replacing the key \
             pair instead changes the published signature public key, and every launcher and \
             server must fetch the metadata again",
        )
    })?;
    std::str::from_utf8(opened.plaintext())
        .ok()
        .and_then(|pem| parse_private_key_pem(pem).ok())
        .ok_or_else(|| {
            AsterError::config_error(
                "the stored yggdrasil signature private key does not hold an RSA private key",
            )
        })
}

fn generate_rsa_key(bits: usize) -> Result<RsaPrivateKey> {
    tracing::debug!(bits, "generating yggdrasil signature private key");
    let mut rng = rand::rng();
    RsaPrivateKey::new(&mut rng, bits)
        .map_err(|_| AsterError::internal_error("failed to generate yggdrasil signature key"))
}

/// Parses a plaintext private key PEM. The error never quotes the input.
fn parse_private_key_pem(pem: &str) -> Result<RsaPrivateKey> {
    RsaPrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| RsaPrivateKey::from_pkcs1_pem(pem))
        .map_err(|_| AsterError::config_error("invalid yggdrasil signature private key PEM"))
}

fn public_key_pem(private_key: &RsaPrivateKey) -> Result<String> {
    tracing::debug!("encoding yggdrasil signature public key pem");
    let public_key = RsaPublicKey::from(private_key);
    public_key
        .to_public_key_pem(LineEnding::LF)
        .map(|pem| pem.to_string())
        .map_err(|_| AsterError::config_error("failed to derive yggdrasil signature public key"))
}

#[cfg(test)]
mod tests;
