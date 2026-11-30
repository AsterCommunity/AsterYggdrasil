use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;

pub const STEVE_HASH: &str = "082fdbe1403d09fcf030464bf754439ee79e9287bb15efbe2f54d02f60108133";
pub const ALEX_HASH: &str = "394b483392052fb28d6271c736ba0df0394223c93b6348f1f1d135fdb7412daa";

const STEVE_BYTES: &[u8] = include_bytes!("assets/steve.png");
const ALEX_BYTES: &[u8] = include_bytes!("assets/alex.png");

/// A built-in default skin served when a profile has no texture bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultSkin {
    /// SHA-256 hex hash of [`Self::bytes`]; doubles as the stored asset hash.
    pub hash: &'static str,
    /// Embedded PNG payload compiled into the binary.
    pub bytes: &'static [u8],
    /// Whether this skin renders the `default` (Steve) or `slim` (Alex) model.
    pub model: MinecraftTextureModel,
    /// Texture width in pixels (always 64).
    pub width: i32,
    /// Texture height in pixels (always 64).
    pub height: i32,
    /// Encoded PNG size in bytes; equals `bytes.len()`.
    pub file_size: i64,
}

/// Picks the default skin for a profile UUID: odd UUIDs get the slim (Alex)
/// skin, even UUIDs get the classic (Steve) skin, mirroring vanilla behavior.
pub fn for_profile_uuid(uuid: &str) -> DefaultSkin {
    if default_skin_model(uuid) == MinecraftTextureModel::Slim {
        return alex();
    }
    steve()
}

/// Looks up an embedded default skin by its SHA-256 hash; `None` for any hash
/// that is not one of the built-in skins.
pub fn by_hash(hash: &str) -> Option<DefaultSkin> {
    match hash {
        STEVE_HASH => Some(steve()),
        ALEX_HASH => Some(alex()),
        _ => None,
    }
}

const fn steve() -> DefaultSkin {
    DefaultSkin {
        hash: STEVE_HASH,
        bytes: STEVE_BYTES,
        model: MinecraftTextureModel::Default,
        width: 64,
        height: 64,
        file_size: STEVE_BYTES.len() as i64,
    }
}

const fn alex() -> DefaultSkin {
    DefaultSkin {
        hash: ALEX_HASH,
        bytes: ALEX_BYTES,
        model: MinecraftTextureModel::Slim,
        width: 64,
        height: 64,
        file_size: ALEX_BYTES.len() as i64,
    }
}

fn default_skin_model(uuid: &str) -> MinecraftTextureModel {
    let Ok(uuid) = uuid::Uuid::parse_str(uuid) else {
        return MinecraftTextureModel::Default;
    };
    if uuid.as_u128() & 1 == 1 {
        MinecraftTextureModel::Slim
    } else {
        MinecraftTextureModel::Default
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;

    #[test]
    fn default_skin_selection_is_stable_from_profile_uuid() {
        assert_eq!(
            for_profile_uuid("00000000000000000000000000000000").model,
            MinecraftTextureModel::Default
        );
        assert_eq!(
            for_profile_uuid("00000000000000000000000000000001").model,
            MinecraftTextureModel::Slim
        );
    }

    #[test]
    fn default_skin_hashes_match_embedded_bytes() {
        assert_eq!(aster_forge_crypto::sha256_hex(STEVE_BYTES), STEVE_HASH);
        assert_eq!(aster_forge_crypto::sha256_hex(ALEX_BYTES), ALEX_HASH);
    }

    #[test]
    fn default_skin_static_metadata_matches_embedded_pngs() {
        for skin in [steve(), alex()] {
            let image = image::load_from_memory(skin.bytes).expect("default skin should decode");
            assert_eq!(skin.width, image.width() as i32);
            assert_eq!(skin.height, image.height() as i32);
            assert_eq!(skin.file_size, skin.bytes.len() as i64);
        }
    }
}
