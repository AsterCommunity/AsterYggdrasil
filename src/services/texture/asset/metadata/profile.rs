//! Profile-scoped texture projections: the bindings of one profile rendered
//! as serialized metadata, with the default-skin stand-in entry.

use crate::db::repository::{minecraft_profile_texture_repo, wardrobe_item_repo};
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState};
use crate::services::texture::builtin as default_skin;
use crate::services::texture::{MinecraftTextureMetadata, MinecraftTextureMetadataSource};
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureType;

/// Lists every texture binding on the profile, one entry per occupied slot.
pub async fn textures_for_profile<S: DatabaseRuntimeState>(
    state: &S,
    profile_id: i64,
) -> Result<Vec<minecraft_profile_texture_repo::ProfileTexture>> {
    let textures =
        minecraft_profile_texture_repo::list_by_profile(state.reader_db(), profile_id).await?;
    tracing::debug!(
        profile_id,
        count = textures.len(),
        "listed textures for profile"
    );
    Ok(textures)
}

/// Builds serialized metadata for every texture bound to the profile,
/// appending the UUID-derived default skin entry when the skin slot is empty
/// so clients always see a wearable skin.
pub async fn texture_metadata_for_profile<S>(
    state: &S,
    profile: &minecraft_profile::Model,
) -> Result<Vec<MinecraftTextureMetadata>>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + AccountRuntimeState,
{
    let textures =
        minecraft_profile_texture_repo::list_by_profile(state.reader_db(), profile.id).await?;
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        count = textures.len(),
        "building texture metadata for profile"
    );
    let texture_ids = textures
        .iter()
        .map(|texture| texture.texture.id)
        .collect::<Vec<_>>();
    let wardrobe_by_texture =
        wardrobe_item_repo::list_for_texture_ids(state.reader_db(), &texture_ids).await?;
    let mut metadata = textures
        .iter()
        .map(|texture| {
            let display_name = wardrobe_by_texture
                .get(&texture.texture.id)
                .and_then(|item| item.display_name.clone());
            texture_metadata(state, profile, texture, display_name.as_deref())
        })
        .collect::<Vec<_>>();
    if !metadata
        .iter()
        .any(|texture| texture.texture_type == MinecraftTextureType::Skin)
    {
        metadata.push(default_skin_metadata(state, profile)?);
    }
    Ok(metadata)
}

/// Maps one profile texture binding into [`MinecraftTextureMetadata`],
/// deriving the texture and preview URLs from the runtime Yggdrasil policy.
/// Pure projection; no database access.
pub fn texture_metadata<S>(
    state: &S,
    profile: &minecraft_profile::Model,
    texture: &minecraft_profile_texture_repo::ProfileTexture,
    display_name: Option<&str>,
) -> MinecraftTextureMetadata
where
    S: RuntimeConfigRuntimeState,
{
    MinecraftTextureMetadata {
        id: texture.binding.id,
        texture_id: texture.texture.id,
        name: super::texture_display_name(display_name, &texture.texture),
        display_name: display_name.map(str::to_string),
        profile_id: profile.id,
        profile_uuid: profile.uuid.clone(),
        profile_name: profile.name.clone(),
        hash: texture.texture.hash.clone(),
        texture_type: texture.binding.texture_type,
        texture_model: texture.texture.texture_model,
        width: texture.texture.width,
        height: texture.texture.height,
        file_size: texture.texture.file_size,
        mime_type: texture.texture.mime_type.clone(),
        // Site-scoped public image route: the panel renders this DTO and must
        // never load the launcher protocol pair under `/api/yggdrasil`.
        url: crate::services::texture::texture_site_image_url(&texture.texture.hash),
        preview_url: crate::services::texture::current_texture_preview_url(
            state.runtime_config(),
            &texture.texture.hash,
            texture.binding.texture_type,
            texture.texture.texture_model,
        ),
        source: MinecraftTextureMetadataSource::Bound,
        created_at: texture.binding.created_at,
        updated_at: texture.binding.updated_at,
    }
}

/// Builds [`MinecraftTextureMetadata`] for the built-in default skin chosen
/// from the profile UUID; used as the stand-in entry when no skin is bound.
pub fn default_skin_metadata<S>(
    state: &S,
    profile: &minecraft_profile::Model,
) -> Result<MinecraftTextureMetadata>
where
    S: RuntimeConfigRuntimeState,
{
    let skin = default_skin::for_profile_uuid(&profile.uuid);
    Ok(MinecraftTextureMetadata {
        id: 0,
        texture_id: 0,
        name: "Default skin".to_string(),
        display_name: None,
        profile_id: profile.id,
        profile_uuid: profile.uuid.clone(),
        profile_name: profile.name.clone(),
        hash: skin.hash.to_string(),
        texture_type: MinecraftTextureType::Skin,
        texture_model: skin.model,
        width: skin.width,
        height: skin.height,
        file_size: skin.file_size,
        mime_type: "image/png".to_string(),
        // Same site-scoped public image route as bound textures; the route
        // serves the embedded default skins by hash, so the panel's stand-in
        // entry keeps rendering without touching a protocol route.
        url: crate::services::texture::texture_site_image_url(skin.hash),
        preview_url: crate::services::texture::current_texture_preview_url(
            state.runtime_config(),
            skin.hash,
            MinecraftTextureType::Skin,
            skin.model,
        ),
        source: MinecraftTextureMetadataSource::Default,
        created_at: profile.created_at,
        updated_at: profile.updated_at,
    })
}
