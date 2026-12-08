//! Wardrobe collection entry entity.

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    schema(as = WardrobeItemModelEntity)
)]
#[sea_orm(table_name = "wardrobe_items")]
/// Wardrobe membership for one texture asset: the explicit row form of "this
/// asset is in the owner's wardrobe". The owning user is inherited from the
/// texture asset's `user_id`. Absence of a row means the asset is not part
/// of any wardrobe.
pub struct Model {
    /// Auto-incrementing primary key.
    #[sea_orm(primary_key)]
    pub id: i64,
    /// Owning user account (denormalized from the texture asset's owner).
    pub user_id: i64,
    /// Texture asset this entry collects; unique — a texture belongs to at
    /// most one wardrobe.
    #[sea_orm(unique)]
    pub texture_id: i64,
    /// Owner-chosen label shown in their wardrobe list.
    pub display_name: Option<String>,
    /// `{texture_type}:{texture_model}:{hash}` of the collected asset,
    /// unique per user. NULL only for duplicates that predate the constraint
    /// (grandfathered by `m20261130_000001`); written by the repository on
    /// every insert and model change, never by callers.
    pub fingerprint: Option<String>,
    /// When the entry was created.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
/// Relation to the collected texture asset.
pub enum Relation {
    /// Texture asset this entry collects.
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
