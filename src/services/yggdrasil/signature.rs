//! Yggdrasil texture property signing helpers.

use crate::config::definitions::{CONFIG_REGISTRY, Product};
use crate::config::yggdrasil::{DEFAULT_YGGDRASIL_API_ROOT, RuntimeYggdrasilPolicy};
use crate::config::yggdrasil::{YGGDRASIL_SIGNATURE_PRIVATE_KEY, YGGDRASIL_SIGNATURE_PUBLIC_KEY};
use crate::errors::{AsterError, Result};
use aster_forge_config::system::{
    SealedSecret, SyncConfigSnapshot, SystemConfigEntry, SystemConfigStore, SystemConfigUpsert,
};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_migration::secrets::{SealedSecretSubject, SealedSetting, SecretKeys};
use base64::Engine;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{
    DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey, LineEnding,
};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::{PrivateKey, PublicKey};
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

/// The signing key's sealed setting.
const SIGNING_KEY: SealedSecretSubject =
    SealedSecretSubject::Setting(SealedSetting::SignaturePrivateKey);

/// The signature public key (PEM) published in the Yggdrasil metadata: the stored public key,
/// which startup ([`ensure_signature_key`]) and the rotate action keep matching the private key,
/// so the metadata never opens the private key.
pub fn signature_public_key(policy: &RuntimeYggdrasilPolicy) -> &str {
    policy.signature_public_key.trim()
}

/// The signature public key in the Base64 DER X.509 SubjectPublicKeyInfo form
/// the 26.x `authentication/getPublicKeys` key set serves. The PEM the
/// metadata publishes and this encoding share one stored key: startup and the
/// rotate action keep the stored public key matching the private one.
///
/// # Errors
///
/// A configuration error when the stored public key is not a valid RSA
/// public-key PEM.
pub fn signature_public_key_spki_base64(policy: &RuntimeYggdrasilPolicy) -> Result<String> {
    let public_key =
        rsa::PublicKey::from_public_key_pem(signature_public_key(policy)).map_err(|error| {
            AsterError::config_error(format!(
                "invalid yggdrasil signature public key PEM: {error}"
            ))
        })?;
    let der = public_key.to_public_key_der().map_err(|error| {
        AsterError::internal_error(format!(
            "failed to encode yggdrasil signature public key as X.509 SubjectPublicKeyInfo: {error}"
        ))
    })?;
    Ok(base64::engine::general_purpose::STANDARD.encode(der.as_bytes()))
}

/// Signs a `textures` property value with RSA-SHA1 (PKCS#1 v1.5) and returns
/// the base64 signature, matching the Mojang/authlib-injector signature
/// scheme clients verify against the published public key. `None` when no
/// private key is configured, in which case properties stay unsigned. The
/// sealed private key is opened here, with `keys`; elsewhere only in the
/// key's lifecycle (startup, rotation).
///
/// # Errors
///
/// A configuration error when the stored key does not open or is not an RSA key.
pub fn sign_texture_property(
    policy: &RuntimeYggdrasilPolicy,
    keys: &SecretKeys,
    value: &str,
) -> Result<Option<String>> {
    let Some(private_key) = open_private_key(&policy.signature_private_key, keys)? else {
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

/// Loads the persistent signature private key from system config, opening it
/// with `keys` and syncing its public key; when none is set, generates a
/// 4096-bit RSA key pair and stores the private key sealed. Returns whether a
/// key was generated. Called from startup so a signature key always exists
/// before the server starts answering protocol requests; a stored key the
/// master key does not open refuses startup, naming `secrets.master_key`.
///
/// Key generation is serialized on the key's own config row (which startup
/// config seeding always creates, empty): two concurrent first boots must
/// not each mint a different RSA key and have the second upsert overwrite
/// the first — the overwritten key's runtime copy and signed artifacts
/// would then mismatch the published public key. The row lock requires the
/// check-and-generate to run inside one transaction.
///
/// # Errors
///
/// A configuration error when the stored key does not open or is not an RSA
/// key; a database error otherwise.
pub async fn ensure_signature_key(
    store: &SystemConfigStore,
    db: &DatabaseConnection,
    keys: &SecretKeys,
) -> Result<bool> {
    tracing::debug!("ensuring persistent yggdrasil signature key");
    aster_forge_db::transaction::with_transaction(db, async |txn| {
        let existing = store
            .lock_key_in(txn, YGGDRASIL_SIGNATURE_PRIVATE_KEY.key())
            .await?
            .into_row();
        if !existing.value.is_empty() {
            let private_key = open_private_key_pem(&existing.value, keys)?;
            sync_public_key_config(store, txn, &private_key, None).await?;
            tracing::debug!("persistent yggdrasil signature key already exists");
            return Ok(false);
        }

        let private_key = generate_private_key_pem(SIGNATURE_KEY_BITS)?;
        upsert_signature_setting(
            store,
            txn,
            YGGDRASIL_SIGNATURE_PRIVATE_KEY.key(),
            &seal_private_key(keys, &private_key)?,
            None,
        )
        .await?;
        sync_public_key_config(store, txn, &private_key, None).await?;
        tracing::info!("generated persistent Yggdrasil signature key");
        Ok(true)
    })
    .await
}

/// `private_key_pem` sealed as the signing key: the stored form of its setting.
///
/// # Errors
///
/// An internal error when sealing fails.
pub fn seal_private_key(keys: &SecretKeys, private_key_pem: &str) -> Result<String> {
    keys.seal(&SIGNING_KEY, private_key_pem).map_err(|error| {
        AsterError::internal_error(format!(
            "sealing the yggdrasil signature private key failed: {error}"
        ))
    })
}

/// Generates an RSA private key of the given size and returns it as
/// PKCS#8 PEM with LF line endings.
pub fn generate_private_key_pem(bits: usize) -> Result<String> {
    tracing::debug!(bits, "generating yggdrasil signature private key");
    let mut rng = rand::rng();
    let private_key = PrivateKey::new(&mut rng, bits).map_err(|error| {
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

/// Writes one signature setting in its stored form (the private key's envelope, the public key's
/// PEM) in `txn`, checked by the registry against the rows `txn` sees.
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

/// The signing key the sealed setting holds, opened; `None` when it is not set.
fn open_private_key(sealed: &SealedSecret, keys: &SecretKeys) -> Result<Option<PrivateKey>> {
    let Some(envelope) = sealed.envelope() else {
        return Ok(None);
    };
    let pem = open_private_key_pem(envelope.as_str(), keys)?;
    tracing::debug!("parsing configured yggdrasil signature private key");
    parse_private_key_pem(pem.trim()).map(Some)
}

/// The PEM a stored envelope holds; a key that does not open is a configuration error naming
/// `secrets.master_key`.
fn open_private_key_pem(envelope: &str, keys: &SecretKeys) -> Result<String> {
    keys.open(&SIGNING_KEY, envelope)
        .map_err(|error| AsterError::config_error(error.to_string()))
}

fn parse_private_key_pem(pem: &str) -> Result<PrivateKey> {
    PrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| PrivateKey::from_pkcs1_pem(pem))
        .map_err(|error| {
            AsterError::config_error(format!(
                "invalid yggdrasil signature private key PEM: {error}"
            ))
        })
}

fn public_key_pem(private_key: &PrivateKey) -> Result<String> {
    tracing::debug!("encoding yggdrasil signature public key pem");
    let public_key = PublicKey::from(private_key);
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
mod tests;
