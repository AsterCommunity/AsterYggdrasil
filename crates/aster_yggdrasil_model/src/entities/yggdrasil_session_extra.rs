//! A launcher session's extras (`yggdrasil_session_extras`): the Yggdrasil protocol state beside
//! Forge's bearer session row (`aster_forge_auth_sessions`), keyed by the session's `sid` and
//! deleted with it. The `accessToken` itself is Forge's bearer token, stored only as its hash.

use sea_orm::entity::prelude::*;

/// One launcher session's protocol state.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "yggdrasil_session_extras")]
pub struct Model {
    /// The session's `sid` (`aster_forge_auth::SessionId`).
    #[sea_orm(primary_key, auto_increment = false)]
    pub session_id: String,
    /// The launcher's `clientToken`.
    pub client_token: String,
    /// The selected Minecraft profile; `NULL` before selection or after the profile was deleted.
    pub selected_profile_id: Option<i64>,
    /// When a rename of the selected profile made the token temporarily invalid: `validate`
    /// refuses it and `refresh` renews it.
    pub temporarily_invalidated_at: Option<DateTimeUtc>,
    /// The launcher's user agent at `authenticate`.
    pub user_agent: Option<String>,
    /// The launcher's client address at `authenticate`.
    pub ip_address: Option<String>,
}

/// Relations of a launcher session's extras.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    /// The selected Minecraft profile.
    #[sea_orm(
        belongs_to = "super::minecraft_profile::Entity",
        from = "Column::SelectedProfileId",
        to = "super::minecraft_profile::Column::Id"
    )]
    SelectedProfile,
}

impl Related<super::minecraft_profile::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::SelectedProfile.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
