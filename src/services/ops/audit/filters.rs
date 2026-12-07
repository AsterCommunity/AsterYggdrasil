use chrono::{DateTime, Utc};
use serde::Deserialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::{IntoParams, ToSchema};

use aster_yggdrasil_model::types::audit::AuditEntityType;

#[derive(Debug, Deserialize)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(IntoParams, ToSchema)
)]
/// Query-string filters for the admin audit log listing and export endpoints.
pub struct AuditLogFilterQuery {
    /// Only records authored by this user ID.
    pub user_id: Option<i64>,
    /// Only records of this audit action (wire string).
    pub action: Option<String>,
    /// Only records targeting this entity class.
    pub entity_type: Option<AuditEntityType>,
    /// Only records targeting this entity row ID.
    pub entity_id: Option<i64>,
    /// Inclusive lower time bound, RFC 3339; a malformed value is refused with
    /// `400 request.malformed` instead of being ignored.
    pub after: Option<DateTime<Utc>>,
    /// Inclusive upper time bound, RFC 3339; a malformed value is refused with
    /// `400 request.malformed` instead of being ignored.
    pub before: Option<DateTime<Utc>>,
}

/// Parsed service-layer filters consumed by the audit log repository.
pub struct AuditLogFilters {
    /// Only records authored by this user ID.
    pub user_id: Option<i64>,
    /// Only records of this audit action.
    pub action: Option<String>,
    /// Only records targeting this entity class.
    pub entity_type: Option<AuditEntityType>,
    /// Only records targeting this entity row ID.
    pub entity_id: Option<i64>,
    /// Inclusive lower time bound (UTC).
    pub after: Option<DateTime<Utc>>,
    /// Inclusive upper time bound (UTC).
    pub before: Option<DateTime<Utc>>,
}

impl AuditLogFilters {
    /// The filters as Forge's audit store reads them, for the CSV export.
    pub(crate) fn forge_filter(&self) -> aster_forge_audit::AuditLogFilter<'_> {
        aster_forge_audit::AuditLogFilter {
            user_id: self.user_id,
            action: self.action.as_deref(),
            entity_type: self.entity_type.map(AuditEntityType::as_str),
            entity_id: self.entity_id,
            after: self.after,
            before: self.before,
        }
    }

    /// Converts query filters. The time bounds were already parsed when the
    /// query was extracted, so a malformed bound never reaches this point.
    pub fn from_query(query: &AuditLogFilterQuery) -> Self {
        Self {
            user_id: query.user_id,
            action: query.action.clone(),
            entity_type: query.entity_type,
            entity_id: query.entity_id,
            after: query.after,
            before: query.before,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AuditLogFilterQuery, AuditLogFilters};
    use actix_web::web::Query;
    use aster_yggdrasil_model::types::audit::AuditEntityType;

    #[test]
    fn from_query_preserves_scalar_filters_and_parses_rfc3339_bounds() {
        let query = Query::<AuditLogFilterQuery>::from_query(
            "user_id=42&action=config_update&entity_type=system_config&entity_id=7\
             &after=2026-06-06T01:02:03%2B08:00&before=2026-06-07T01:02:03Z",
        )
        .expect("a well-formed query parses");
        let filters = AuditLogFilters::from_query(&query);

        assert_eq!(filters.user_id, Some(42));
        assert_eq!(filters.action.as_deref(), Some("config_update"));
        assert_eq!(filters.entity_type, Some(AuditEntityType::SystemConfig));
        assert_eq!(filters.entity_id, Some(7));
        assert_eq!(
            filters.after.unwrap().to_rfc3339(),
            "2026-06-05T17:02:03+00:00"
        );
        assert_eq!(
            filters.before.unwrap().to_rfc3339(),
            "2026-06-07T01:02:03+00:00"
        );
    }

    /// A malformed bound must not silently widen the selection to every row.
    #[test]
    fn malformed_time_bounds_are_refused_at_extraction() {
        for query in [
            "after=not-a-date",
            "before=2026-99-99T00:00:00Z",
            "after=2026-06-06",
        ] {
            assert!(
                Query::<AuditLogFilterQuery>::from_query(query).is_err(),
                "{query} must be refused"
            );
        }
        let unbounded = Query::<AuditLogFilterQuery>::from_query("action=config_update")
            .expect("bounds are optional");
        assert_eq!(unbounded.after, None);
        assert_eq!(unbounded.before, None);
    }
}
