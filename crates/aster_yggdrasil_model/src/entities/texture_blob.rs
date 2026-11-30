//! Content-addressed texture object entity.

use crate::types::yggdrasil::MinecraftTextureBlobState;
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    schema(as = MinecraftTextureBlobModelEntity)
)]
#[sea_orm(table_name = "minecraft_texture_blobs")]
/// Physical texture object metadata and its publication/cleanup lifecycle.
pub struct Model {
    /// Stable blob row identifier.
    #[sea_orm(primary_key)]
    pub id: i64,
    /// Content identity. One active blob generation exists per hash.
    pub hash: String,
    /// Unique key for the active generation; NULL for retired generations.
    pub active_hash: Option<String>,
    /// Object-storage key for this blob generation.
    pub storage_key: String,
    /// Validated object MIME type.
    pub mime_type: String,
    /// Stored object size in bytes.
    pub file_size: i64,
    /// Number of texture asset rows referencing this blob.
    pub ref_count: i32,
    /// Publication/cleanup state.
    pub state: MinecraftTextureBlobState,
    /// When an unreferenced cleanup interval began.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub cleanup_pending_since: Option<DateTimeUtc>,
    /// Creation time.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTimeUtc,
    /// Last lifecycle update.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
/// Relations from a blob to its logical texture assets.
pub enum Relation {
    /// Texture assets referencing this blob.
    #[sea_orm(has_many = "super::minecraft_texture::Entity")]
    MinecraftTextures,
}

impl Related<super::minecraft_texture::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::MinecraftTextures.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
