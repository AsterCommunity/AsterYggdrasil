//! Yggdrasil's one per-account table, `account_profiles` (Forge's `ACCOUNT_PROFILES_TABLE`): what
//! the product keeps about an account beside Forge's account table, keyed by the account's id.
//! The username, address, password, status and session version are Forge's
//! (`aster_forge_auth::accounts::Account`).

use crate::types::user::{AvatarSource, UserRole};
use sea_orm::entity::prelude::*;

/// One account's product row.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "account_profiles")]
pub struct Model {
    /// The account's id (`aster_forge_auth::AccountId`), a key into Forge's account table.
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    /// The account's role in Yggdrasil.
    pub role: UserRole,
    /// The display name, if the user set one.
    pub display_name: Option<String>,
    /// Where the avatar comes from.
    pub avatar_source: AvatarSource,
    /// The stored avatar's object key, for an uploaded avatar.
    pub avatar_key: Option<String>,
    /// Bumped on every avatar change, for cache busting.
    pub avatar_version: i32,
    /// The user group the account belongs to; `None` means the default group.
    pub user_group_id: Option<i64>,
    /// When the account was created.
    pub created_at: DateTimeUtc,
    /// When this row last changed.
    pub updated_at: DateTimeUtc,
}

/// Relations from an account's product row to the product rows keyed by the account.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    /// The account's Minecraft profiles.
    #[sea_orm(has_many = "super::minecraft_profile::Entity")]
    MinecraftProfiles,
    /// The account's passkeys.
    #[sea_orm(has_many = "super::passkey::Entity")]
    Passkeys,
    /// The operator's permission scopes.
    #[sea_orm(has_many = "super::user_operator_scope::Entity")]
    UserOperatorScopes,
    /// The user group the account belongs to, when assigned explicitly.
    #[sea_orm(
        belongs_to = "super::user_group::Entity",
        from = "Column::UserGroupId",
        to = "super::user_group::Column::Id"
    )]
    UserGroup,
}

impl Related<super::minecraft_profile::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::MinecraftProfiles.def()
    }
}

impl Related<super::passkey::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Passkeys.def()
    }
}

impl Related<super::user_operator_scope::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::UserOperatorScopes.def()
    }
}

impl Related<super::user_group::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::UserGroup.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
