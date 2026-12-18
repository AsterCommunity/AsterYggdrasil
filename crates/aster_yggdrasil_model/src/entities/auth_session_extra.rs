//! A panel session's extras (`auth_session_extras`): what the device list shows beside Forge's
//! session row (`aster_forge_auth_sessions`), keyed by the session's `sid` and deleted with it.

use sea_orm::entity::prelude::*;

/// One panel session's extras.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "auth_session_extras")]
pub struct Model {
    /// The session's `sid` (`aster_forge_auth::SessionId`).
    #[sea_orm(primary_key, auto_increment = false)]
    pub session_id: String,
    /// The user agent that signed in or last refreshed.
    pub user_agent: Option<String>,
    /// The client address that signed in or last refreshed.
    pub ip_address: Option<String>,
    /// The last sign-in or refresh.
    pub last_seen_at: DateTimeUtc,
}

/// No relations: Forge's session table has no product entity.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
