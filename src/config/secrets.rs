//! `[secrets]` section: the master key every product secret stored at rest is sealed with.
//!
//! One key serves every purpose; each purpose seals with its own `SecretContext`, which derives
//! an independent subkey (`aster_yggdrasil_migration::secrets`: the external sign-in providers'
//! client secrets, the SMTP password and the Yggdrasil signing key). The key is generated on
//! first start and written to the configuration file; every instance sharing a database must use
//! the same key, and losing it loses every sealed secret.

use aster_forge_config::ValidatableConfig;
use aster_forge_crypto::MasterKey;
use aster_yggdrasil_migration::secrets::SecretKeys;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The configuration key, for the generated secrets and operator messages.
pub const MASTER_KEY_PATH: [&str; 2] = ["secrets", "master_key"];

/// `[secrets]` section.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SecretsConfig {
    /// The master key, validated when the file is read: a weak, padded or malformed key refuses
    /// startup with the problem named.
    #[serde(
        deserialize_with = "deserialize_master_key",
        serialize_with = "serialize_master_key"
    )]
    pub master_key: MasterKey,
}

impl Default for SecretsConfig {
    /// A freshly generated key, for a configuration file written on first start.
    fn default() -> Self {
        Self {
            master_key: MasterKey::generate(),
        }
    }
}

impl SecretsConfig {
    /// The keys every product secret is sealed and opened with.
    #[must_use]
    pub fn keys(&self) -> SecretKeys {
        SecretKeys::new(self.master_key.clone())
    }
}

/// A fresh master key, as the configuration file stores it on first start.
pub(crate) fn generate_master_key() -> String {
    MasterKey::generate().expose_secret().to_owned()
}

/// The key is checked by its type when it is read.
impl ValidatableConfig for SecretsConfig {
    fn validate(&self) -> aster_forge_config::Result<()> {
        Ok(())
    }
}

fn deserialize_master_key<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<MasterKey, D::Error> {
    let key = String::deserialize(deserializer)?;
    MasterKey::new(key)
        .map_err(|problem| serde::de::Error::custom(format_args!("secrets.master_key: {problem}")))
}

fn serialize_master_key<S: Serializer>(key: &MasterKey, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(key.expose_secret())
}

mod published_samples;

#[cfg(any(test, feature = "operations-cli"))]
pub(crate) use published_samples::is_published_sample;
pub(crate) use published_samples::refuse_published_samples;

#[cfg(test)]
mod tests;
