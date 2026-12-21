//! Serialized metadata projections for texture assets: the profile view, the
//! wardrobe collection view, and the public/admin library catalog view.
//!
//! Split from the byte-serving queries (`asset::query`) so each file holds
//! one concern; every function keeps its name, signature, and behavior.

mod library;
mod profile;
mod wardrobe;

pub use library::{
    admin_texture_library_metadata, admin_texture_library_metadata_by_texture_ids,
    admin_texture_library_metadata_from_rows, latest_round_texture_library_metadata_by_texture_ids,
    public_texture_library_metadata_for_published,
};
pub use profile::{
    default_skin_metadata, texture_metadata, texture_metadata_for_profile, textures_for_profile,
};
pub use wardrobe::{
    wardrobe_texture_metadata, wardrobe_texture_metadata_by_texture_ids,
    wardrobe_texture_metadata_from_rows, wardrobe_texture_metadata_with_tags_on,
};

use crate::db::repository::minecraft_texture_repo;
use crate::runtime::RuntimeConfigRuntimeState;
use crate::services::texture::{MinecraftTextureTagInfo, MinecraftTextureUploaderInfo};
use crate::services::user::account::AccountUser;
use crate::services::user::profile as user_profile;
use crate::services::user::profile::AvatarAudience;
use aster_yggdrasil_model::entities::minecraft_texture_tag;

/// Renders a texture's display label: the wardrobe name when present and
/// non-empty, otherwise the hash prefix.
pub(super) fn texture_display_name(
    display_name: Option<&str>,
    texture: &minecraft_texture_repo::TextureAsset,
) -> String {
    display_name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| texture.hash.chars().take(16).collect())
}

/// Maps a tag row into its serialized [`MinecraftTextureTagInfo`] form.
pub fn texture_tag_info(tag: minecraft_texture_tag::Model) -> MinecraftTextureTagInfo {
    MinecraftTextureTagInfo {
        id: tag.id,
        name: tag.name,
        color: tag.color,
        sort_order: tag.sort_order,
        created_at: tag.created_at,
        updated_at: tag.updated_at,
    }
}

/// Uploader card for a public library texture: display name fallback and the
/// audience-scoped avatar pair.
pub(super) fn texture_uploader_info<S>(
    state: &S,
    user: &AccountUser,
    avatar_audience: Option<AvatarAudience>,
) -> MinecraftTextureUploaderInfo
where
    S: RuntimeConfigRuntimeState,
{
    let name = user
        .profile()
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(user.username())
        .to_owned();
    let avatar = avatar_audience
        .map(|avatar_audience| {
            user_profile::build_profile_info(
                user,
                avatar_audience,
                &user_profile::resolve_gravatar_base_url(state),
            )
            .avatar
        })
        .unwrap_or_else(|| user_profile::AvatarInfo {
            source: aster_yggdrasil_model::types::user::AvatarSource::None,
            url_512: None,
            url_1024: None,
            version: 0,
        });
    MinecraftTextureUploaderInfo {
        id: user.id(),
        username: user.username().to_owned(),
        public_uuid: user.account().public_id().get().simple().to_string(),
        name,
        avatar,
    }
}
