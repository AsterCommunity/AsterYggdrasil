//! Minecraft texture asset repository.
//!
//! Split into private submodules by responsibility; this parent stays the
//! single public path and re-exports every item, so callers keep using
//! `minecraft_texture_repo::…` unchanged.

mod asset;
mod conditions;
mod create;
mod list;
mod search;
#[cfg(test)]
mod tests;
mod wardrobe;

pub use asset::{
    TextureAsset, count_all, count_by_user_id, count_created_between, evidence_snapshot,
    find_by_hash, find_by_id, find_by_id_for_user, find_by_ids, find_public_wardrobe_by_id,
    hash_resolves_to_storage_key, list_all, list_by_hash, list_ids_by_owner, lock_by_id,
};
pub(crate) use conditions::{active_blob_ids_for_hash, blob_hash_condition};
pub(crate) use create::delete_by_id_admin;
#[cfg(test)]
pub use create::set_created_and_updated_at;
pub use create::{CreateMinecraftTexture, create, touch_by_id};
pub use list::{
    AdminTextureLibraryListFilter, TextureListPosition, WardrobeTextureListFilter,
    list_admin_library_textures_cursor, list_by_user_cursor, list_public_wardrobe_cursor,
};
pub use wardrobe::{
    UpdateWardrobeTextureMetadata, find_wardrobe_by_display_name, find_wardrobe_by_fingerprint,
    update_wardrobe_metadata_for_user,
};
