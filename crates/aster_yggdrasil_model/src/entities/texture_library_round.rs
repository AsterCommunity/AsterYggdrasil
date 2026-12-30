//! Public texture library review round entity.

use crate::types::yggdrasil::{
    MinecraftTextureLibraryRoundOrigin, MinecraftTextureLibraryRoundStatus, MinecraftTextureModel,
    MinecraftTextureType,
};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    schema(as = TextureLibraryRoundModelEntity)
)]
#[sea_orm(table_name = "texture_library_rounds")]
/// One review round for a texture asset: created when the texture is
/// submitted to (or administratively taken down into) the public library,
/// and kept forever as history. A texture has at most one **active** round
/// (`pending_review` or `published`) at a time — enforced by the submit
/// path under the texture row lock — and superseded rounds remain as rows
/// with a terminal status.
pub struct Model {
    /// Auto-incrementing primary key; the handle review decisions address.
    #[sea_orm(primary_key)]
    pub id: i64,
    /// Texture asset this round reviews.
    pub texture_id: i64,
    /// Content hash captured when the round opened; survives texture deletion.
    pub texture_hash: String,
    /// Owning account id at round creation; plain evidence, not a foreign key.
    pub texture_owner_user_id: i64,
    /// Texture slot type at round creation.
    pub texture_type: MinecraftTextureType,
    /// Texture model at round creation.
    pub texture_model: MinecraftTextureModel,
    /// Wardrobe display name at round creation, when one existed.
    pub texture_display_name: Option<String>,
    /// How this round was initiated (`user_submission` or an
    /// administrative/report takedown backfill).
    pub origin: MinecraftTextureLibraryRoundOrigin,
    /// Moderation state (`pending_review`, `published`, `rejected`, or
    /// `withdrawn` after a withdrawal, admin unpublish, or report takedown).
    pub status: MinecraftTextureLibraryRoundStatus,
    /// Per-texture sequence number of this round (first round is 1).
    pub round_no: i64,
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
    /// When the round was created.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTimeUtc,
    /// When the round was last modified.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
/// Relation to the tracked texture asset.
pub enum Relation {
    /// Texture asset this round reviews.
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
