//! Audit log entries read back from Forge's audit store, with the product's typed action and
//! entity kind.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::types::audit::{AuditAction, AuditEntityType};

/// One persisted audit trail entry for a security-relevant action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
#[cfg_attr(all(debug_assertions, feature = "openapi"), schema(as = AuditLogModel))]
pub struct AuditLogRecord {
    /// Stable row id.
    pub id: i64,
    /// Acting user id; `0` is the reserved system actor for background and startup events.
    pub user_id: i64,
    /// What happened, from the fixed product audit action set.
    pub action: AuditAction,
    /// Kind of object the action targeted.
    pub entity_type: AuditEntityType,
    /// Numeric id of the targeted object, when it has one.
    pub entity_id: Option<i64>,
    /// Human-readable name of the targeted object captured at action time.
    pub entity_name: Option<String>,
    /// Action-specific detail payload stored as serialized text.
    pub details: Option<String>,
    /// Client IP (truncated to 45 bytes) when one could be resolved.
    pub ip_address: Option<String>,
    /// Client User-Agent header (truncated to 512 bytes) when present.
    pub user_agent: Option<String>,
    /// When the action was recorded.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: DateTime<Utc>,
}

/// A stored audit entry holds a value outside the product's audit value sets.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnknownAuditValue {
    /// The stored action is not an [`AuditAction`].
    #[error("audit log entry {id} has an action outside the product audit actions")]
    Action {
        /// The entry's id.
        id: i64,
    },
    /// The stored entity type is not an [`AuditEntityType`].
    #[error("audit log entry {id} has an entity type outside the product audit entity types")]
    EntityType {
        /// The entry's id.
        id: i64,
    },
}

impl TryFrom<aster_forge_audit::AuditLogEntry> for AuditLogRecord {
    type Error = UnknownAuditValue;

    fn try_from(entry: aster_forge_audit::AuditLogEntry) -> Result<Self, Self::Error> {
        let action = AuditAction::from_str_name(&entry.action)
            .ok_or(UnknownAuditValue::Action { id: entry.id })?;
        let entity_type = AuditEntityType::from_str_name(&entry.entity_type)
            .ok_or(UnknownAuditValue::EntityType { id: entry.id })?;
        Ok(Self {
            id: entry.id,
            user_id: entry.user_id,
            action,
            entity_type,
            entity_id: entry.entity_id,
            entity_name: entry.entity_name,
            details: entry.details,
            ip_address: entry.ip_address,
            user_agent: entry.user_agent,
            created_at: entry.created_at,
        })
    }
}
