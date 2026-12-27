//! User group entity: per-group Minecraft profile and texture quotas.

use aster_forge_validation::name_key::NameKey;
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    schema(as = UserGroupEntity)
)]
#[sea_orm(table_name = "user_groups")]
/// A named quota group. Every account belongs to exactly one group; accounts without an
/// explicit membership fall back to the default group.
pub struct Model {
    /// Auto-incrementing primary key.
    #[sea_orm(primary_key)]
    pub id: i64,
    /// Display name.
    pub name: String,
    /// Case- and form-insensitive key of `name`.
    // Forge's key; written and looked up only through the repository.
    #[sea_orm(unique)]
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub name_key: NameKey,
    /// Maximum Minecraft profiles each member may own; `0` means unlimited.
    pub max_profiles: i64,
    /// Maximum textures each member may own; `0` means unlimited.
    pub max_textures: i64,
    /// Whether this is the default group every account falls back to. The default group
    /// cannot be deleted.
    pub is_default: bool,
    /// When the group was created.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTimeUtc,
    /// When the group last changed.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
/// Relations from a group to its members.
pub enum Relation {
    /// Accounts explicitly assigned to this group.
    #[sea_orm(has_many = "super::account_profile::Entity")]
    Members,
}

impl Related<super::account_profile::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Members.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
