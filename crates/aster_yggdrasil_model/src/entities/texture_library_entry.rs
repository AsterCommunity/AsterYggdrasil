//! Public texture library entry entity.

use crate::types::yggdrasil::MinecraftTextureLibraryEntryStatus;
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    schema(as = TextureLibraryEntryModelEntity)
)]
#[sea_orm(table_name = "texture_library_entries")]
/// Library participation history for one texture asset: a row exists once the
/// texture has entered the public texture library, and its `status` records
/// where it currently stands. Absence of a row means the texture is private
/// and has never joined the library.
pub struct Model {
    /// Auto-incrementing primary key.
    #[sea_orm(primary_key)]
    pub id: i64,
    /// Texture asset this entry tracks; unique — a texture participates at
    /// most once, and withdrawal is expressed by the status rather than by
    /// removing the row.
    #[sea_orm(unique)]
    pub texture_id: i64,
    /// Moderation state (`pending_review`, `published`, `rejected`, or
    /// `withdrawn` after an admin unpublish or report takedown).
    pub status: MinecraftTextureLibraryEntryStatus,
    /// When the texture was submitted for library review.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub submitted_at: Option<DateTimeUtc>,
    /// When the library review was completed.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub reviewed_at: Option<DateTimeUtc>,
    /// Admin who performed the library review.
    pub reviewer_user_id: Option<i64>,
    /// Note the reviewer recorded alongside the decision.
    pub review_note: Option<String>,
    /// When the entry was created.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTimeUtc,
    /// When the entry was last modified.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
/// Relation to the tracked texture asset.
pub enum Relation {
    /// Texture asset this entry tracks.
    #[sea_orm(
        belongs_to = "super::minecraft_texture::Entity",
        from = "Column::TextureId",
        to = "super::minecraft_texture::Column::Id"
    )]
    MinecraftTexture,
}

impl Related<super::minecraft_texture::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::MinecraftTexture.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
