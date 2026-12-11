//! Administrator overview aggregation.

use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::db::repository::{background_task_repo, minecraft_profile_repo, minecraft_texture_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::ops::audit::{self, AuditLogEntry};
use crate::services::ops::health::{self, SystemInfoResponse};
use crate::services::ops::task;
use crate::services::ops::task::types::{RuntimeSystemHealthStatus, RuntimeTaskResult};
use aster_yggdrasil_model::types::audit::AuditAction;
use aster_yggdrasil_model::types::task::BackgroundTaskStatus;
const RECENT_ACTIVITY_LIMIT: u64 = 6;
const ACTIVITY_TREND_DAYS: i64 = 7;
const USER_ACTIVITY_ACTIONS: &[AuditAction] = &[
    AuditAction::UserRegister,
    AuditAction::UserLogin,
    AuditAction::UserLogout,
    AuditAction::UserRefreshToken,
    AuditAction::UserRevokeSession,
    AuditAction::UserRevokeOtherSessions,
    AuditAction::UserChangePassword,
    AuditAction::UserConfirmRegistration,
    AuditAction::UserRequestEmailChange,
    AuditAction::UserResendEmailChange,
    AuditAction::UserConfirmEmailChange,
    AuditAction::UserRequestPasswordReset,
    AuditAction::UserConfirmPasswordReset,
    AuditAction::UserUpdateProfile,
    AuditAction::UserPasskeyRegister,
    AuditAction::UserPasskeyRename,
    AuditAction::UserPasskeyDelete,
    AuditAction::UserPasskeyLogin,
    AuditAction::UserExternalAuthLogin,
    AuditAction::UserExternalAuthLink,
    AuditAction::UserExternalAuthUnlink,
    AuditAction::MinecraftProfileCreate,
    AuditAction::MinecraftProfileRename,
    AuditAction::MinecraftProfileDelete,
    AuditAction::MinecraftTextureUpload,
    AuditAction::MinecraftTextureBind,
    AuditAction::MinecraftTextureDelete,
    AuditAction::YggdrasilAuthenticate,
    AuditAction::YggdrasilRefreshToken,
    AuditAction::YggdrasilInvalidateToken,
    AuditAction::YggdrasilSignout,
    AuditAction::YggdrasilJoinServer,
];
const YGGDRASIL_ACTIVITY_ACTIONS: &[AuditAction] = &[
    AuditAction::YggdrasilAuthenticate,
    AuditAction::YggdrasilRefreshToken,
    AuditAction::YggdrasilInvalidateToken,
    AuditAction::YggdrasilSignout,
    AuditAction::YggdrasilJoinServer,
];

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Platform-wide counts for the admin overview cards.
pub struct AdminOverviewSummary {
    /// All registered user accounts.
    pub total_users: u64,
    /// All live Minecraft profiles.
    pub minecraft_profile_count: u64,
    /// All stored texture records.
    pub texture_count: u64,
    /// Currently unrevoked auth sessions.
    pub active_session_count: u64,
    /// Currently valid Yggdrasil access tokens.
    pub active_yggdrasil_token_count: u64,
    /// Background tasks currently being executed.
    pub processing_task_count: u64,
    /// Background tasks waiting to run, including retry-scheduled ones.
    pub pending_task_count: u64,
}

/// Verdict for one platform service shown in the overview service grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub enum AdminOverviewServiceStatusKind {
    /// Service is operating normally.
    Ok,
    /// Service needs attention (e.g. a queue is backing up).
    Warning,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// One platform service's status line for the admin overview service grid.
pub struct AdminOverviewServiceStatus {
    /// Stable service identifier (e.g. `database`, `background_tasks`).
    pub key: String,
    /// Verdict for this service.
    pub status: AdminOverviewServiceStatusKind,
    /// Primary measurement shown for the service, preformatted.
    pub metric: Option<String>,
    /// Secondary explanatory text, when the service has more to say.
    pub detail: Option<String>,
}

/// System health verdict shown in the overview; `Unknown` when no health
/// check has run yet or the report is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
pub enum AdminOverviewSystemHealthStatus {
    /// No health report available.
    Unknown,
    /// All checked components operational.
    Healthy,
    /// Operational with fallbacks in effect.
    Degraded,
    /// Some components not operational.
    Unhealthy,
}

impl From<RuntimeSystemHealthStatus> for AdminOverviewSystemHealthStatus {
    fn from(value: RuntimeSystemHealthStatus) -> Self {
        match value {
            RuntimeSystemHealthStatus::Healthy => Self::Healthy,
            RuntimeSystemHealthStatus::Degraded => Self::Degraded,
            RuntimeSystemHealthStatus::Unhealthy => Self::Unhealthy,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// One runtime component's health verdict for the overview health panel.
pub struct AdminOverviewSystemHealthComponent {
    /// Stable component identifier (e.g. `database`, `cache`).
    pub name: String,
    /// Verdict for this component.
    pub status: AdminOverviewSystemHealthStatus,
    /// Human-readable explanation of the verdict.
    pub message: String,
    /// Structured key/value details for diagnostics; omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<aster_forge_runtime::HealthComponentDetail>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Latest known system health for the overview panel, sourced from the most
/// recent health-check and storage-consistency tasks rather than a live
/// probe.
pub struct AdminOverviewSystemHealthSummary {
    /// Worst verdict across all reported components.
    pub status: AdminOverviewSystemHealthStatus,
    /// Per-component verdicts.
    pub components: Vec<AdminOverviewSystemHealthComponent>,
    /// When the sourced report was produced (UTC); absent when no check has
    /// run yet.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub checked_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Background task record the report came from, when one exists.
    pub task_id: Option<i64>,
    /// Report summary line, falling back to the task's status text.
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// One day of platform activity counts for the overview trend chart.
pub struct AdminOverviewTrendPoint {
    /// UTC calendar day this point covers, formatted `YYYY-MM-DD`.
    pub date: String,
    /// Distinct users with a user-scope audit action that day.
    pub active_users: u64,
    /// Distinct profiles with a Yggdrasil audit action that day.
    pub active_players: u64,
    /// Texture uploads recorded that day.
    pub new_textures: u64,
    /// Yggdrasil protocol audit records created that day.
    pub yggdrasil_api_calls: u64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Aggregate admin dashboard response: counters, service statuses, system
/// health, activity trend, and the latest audit entries.
pub struct AdminOverviewResp {
    /// Platform-wide counts.
    pub summary: AdminOverviewSummary,
    /// Per-service status lines for the service grid.
    pub services: Vec<AdminOverviewServiceStatus>,
    /// Latest known system health.
    pub system_health: AdminOverviewSystemHealthSummary,
    /// Daily activity counts for the trend chart.
    pub activity_trend: Vec<AdminOverviewTrendPoint>,
    /// Most recent audit entries for the activity feed.
    pub recent_activity: Vec<AuditLogEntry>,
    /// Process/system metadata (version, uptime, backend choices).
    pub system_info: SystemInfoResponse,
}

/// Aggregates everything the admin dashboard needs: platform counters,
/// per-service statuses, latest system health, the 7-day activity trend, and
/// the most recent audit entries.
pub async fn overview(state: &AppState) -> Result<AdminOverviewResp> {
    let total_users = state
        .accounts
        .accounts()
        .count_in(
            state.reader_db(),
            &aster_forge_auth::accounts::AccountFilter::default(),
            None,
        )
        .await?;
    let minecraft_profile_count = minecraft_profile_repo::count_all(state.reader_db()).await?;
    let texture_count = minecraft_texture_repo::count_all(state.reader_db()).await?;
    // TODO(forge-698): `Sessions::count_live(SessionKind::Browser|Bearer)` (AsterForge #698)
    // replaces these two compile stubs once it is on the consumer.
    let active_session_count = todo_forge_698()?;
    let active_yggdrasil_token_count = todo_forge_698()?;
    let processing_task_count = background_task_repo::count_processing(state.reader_db()).await?;
    let pending_task_count =
        background_task_repo::count_pending_or_retry(state.reader_db()).await?;
    let recent_activity = audit::recent(
        state,
        audit::AuditLogFilters {
            user_id: None,
            action: None,
            entity_type: None,
            entity_id: None,
            after: None,
            before: None,
        },
        RECENT_ACTIVITY_LIMIT,
    )
    .await?;
    let system_health = load_system_health_summary(state).await?;
    let activity_trend = load_activity_trend(state).await?;

    let summary = AdminOverviewSummary {
        total_users,
        minecraft_profile_count,
        texture_count,
        active_session_count,
        active_yggdrasil_token_count,
        processing_task_count,
        pending_task_count,
    };

    let services = vec![
        AdminOverviewServiceStatus {
            key: "database".to_string(),
            status: AdminOverviewServiceStatusKind::Ok,
            metric: Some(format!("{total_users} users")),
            detail: None,
        },
        AdminOverviewServiceStatus {
            key: "yggdrasil".to_string(),
            status: AdminOverviewServiceStatusKind::Ok,
            metric: Some(format!("{active_yggdrasil_token_count} active tokens")),
            detail: None,
        },
        AdminOverviewServiceStatus {
            key: "session".to_string(),
            status: AdminOverviewServiceStatusKind::Ok,
            metric: Some(format!("{active_session_count} active sessions")),
            detail: None,
        },
        AdminOverviewServiceStatus {
            key: "object_storage".to_string(),
            status: AdminOverviewServiceStatusKind::Ok,
            metric: Some(state.texture_storage().backend_name().to_string()),
            detail: Some(format!("{texture_count} texture records")),
        },
        AdminOverviewServiceStatus {
            key: "background_tasks".to_string(),
            status: if pending_task_count > 0 {
                AdminOverviewServiceStatusKind::Warning
            } else {
                AdminOverviewServiceStatusKind::Ok
            },
            metric: Some(format!(
                "{processing_task_count} processing / {pending_task_count} queued"
            )),
            detail: None,
        },
    ];

    Ok(AdminOverviewResp {
        summary,
        services,
        system_health,
        activity_trend,
        recent_activity,
        system_info: health::system_info_response(state),
    })
}

/// Builds the last [`ACTIVITY_TREND_DAYS`] days of per-day activity counts
/// from audit log aggregates.
async fn load_activity_trend(state: &AppState) -> Result<Vec<AdminOverviewTrendPoint>> {
    let today = chrono::Utc::now().date_naive();
    let audit_store = state.audit_store();
    let user_actions = action_wire_values(USER_ACTIVITY_ACTIONS);
    let yggdrasil_actions = action_wire_values(YGGDRASIL_ACTIVITY_ACTIONS);
    let mut points = Vec::new();

    for day_offset in (0..ACTIVITY_TREND_DAYS).rev() {
        let day = today - chrono::Duration::days(day_offset);
        let start = day
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| AsterError::internal_error("midnight should be valid"))?
            .and_utc();
        let end = start + chrono::Duration::days(1);

        points.push(AdminOverviewTrendPoint {
            date: day.format("%Y-%m-%d").to_string(),
            active_users: audit_store
                .count_distinct_users_created_between_with_actions(start, end, &user_actions)
                .await?,
            active_players: audit_store
                .count_distinct_users_created_between_with_actions(start, end, &yggdrasil_actions)
                .await?,
            new_textures: minecraft_texture_repo::count_created_between(
                state.reader_db(),
                start,
                end,
            )
            .await?,
            yggdrasil_api_calls: audit_store
                .count_created_between_with_actions(start, end, &yggdrasil_actions)
                .await?,
        });
    }

    Ok(points)
}

fn action_wire_values(actions: &[AuditAction]) -> Vec<&'static str> {
    actions.iter().map(|action| action.as_str()).collect()
}

async fn load_system_health_summary(state: &AppState) -> Result<AdminOverviewSystemHealthSummary> {
    let mut summary = load_core_system_health_summary(state).await?;
    if let Some(observation) = load_yggdrasil_storage_consistency_observation(state).await? {
        summary.status = worst_system_health_status(summary.status, observation.component.status);
        summary.components.push(observation.component);
        summary.task_id = latest_task_id(
            summary.task_id,
            summary.checked_at,
            observation.task_id,
            observation.checked_at,
        );
        summary.checked_at = latest_checked_at(summary.checked_at, observation.checked_at);
    }

    Ok(summary)
}

async fn load_core_system_health_summary(
    state: &AppState,
) -> Result<AdminOverviewSystemHealthSummary> {
    let task = task::runtime::find_latest_system_runtime_by_task_name(
        state,
        task::SystemRuntimeTaskKind::SystemHealthCheck,
    )
    .await?;
    let Some(task) = task else {
        return Ok(unknown_system_health(None, None, None));
    };

    let checked_at = task.finished_at.or(Some(task.updated_at));
    let task_id = Some(task.id);
    let fallback_summary = task.status_text.clone();
    let Some(result_json) = task.result_json.as_ref() else {
        return Ok(unknown_system_health(task_id, checked_at, fallback_summary));
    };

    let result = match serde_json::from_str::<RuntimeTaskResult>(result_json.as_ref()) {
        Ok(result) => result,
        Err(error) => {
            tracing::warn!(
                task_id = task.id,
                error = %error,
                "failed to decode latest system health task result"
            );
            return Ok(unknown_system_health(task_id, checked_at, fallback_summary));
        }
    };

    let summary = result.summary.or(fallback_summary);
    let Some(system_health) = result.system_health else {
        return Ok(unknown_system_health(task_id, checked_at, summary));
    };

    Ok(AdminOverviewSystemHealthSummary {
        status: system_health.status.into(),
        components: system_health
            .components
            .into_iter()
            .map(|component| AdminOverviewSystemHealthComponent {
                name: component.name,
                status: component.status.into(),
                message: component.message,
                details: component.details,
            })
            .collect(),
        checked_at,
        task_id,
        summary,
    })
}

#[derive(Debug, Clone)]
struct AdminOverviewHealthObservation {
    component: AdminOverviewSystemHealthComponent,
    checked_at: Option<chrono::DateTime<chrono::Utc>>,
    task_id: Option<i64>,
}

async fn load_yggdrasil_storage_consistency_observation(
    state: &AppState,
) -> Result<Option<AdminOverviewHealthObservation>> {
    let task = task::runtime::find_latest_system_runtime_by_task_name(
        state,
        task::SystemRuntimeTaskKind::YggdrasilStorageConsistencyCheck,
    )
    .await?;
    let Some(task) = task else {
        return Ok(None);
    };

    let checked_at = task.finished_at.or(Some(task.updated_at));
    let result_summary =
        task.result_json.as_ref().and_then(|result_json| {
            match serde_json::from_str::<RuntimeTaskResult>(result_json.as_ref()) {
                Ok(result) => result.summary,
                Err(error) => {
                    tracing::warn!(
                        task_id = task.id,
                        error = %error,
                        "failed to decode latest yggdrasil storage consistency task result"
                    );
                    None
                }
            }
        });
    let status = match task.status {
        BackgroundTaskStatus::Succeeded => AdminOverviewSystemHealthStatus::Healthy,
        BackgroundTaskStatus::Failed => AdminOverviewSystemHealthStatus::Unhealthy,
        BackgroundTaskStatus::Pending
        | BackgroundTaskStatus::Processing
        | BackgroundTaskStatus::Retry => AdminOverviewSystemHealthStatus::Degraded,
        BackgroundTaskStatus::Canceled => AdminOverviewSystemHealthStatus::Unknown,
    };
    let message = task
        .last_error
        .clone()
        .or_else(|| result_summary.clone())
        .or_else(|| task.status_text.clone())
        .unwrap_or_else(|| format!("Yggdrasil storage consistency task {}", task.status));

    Ok(Some(AdminOverviewHealthObservation {
        component: AdminOverviewSystemHealthComponent {
            name: "yggdrasil_storage_consistency".to_string(),
            status,
            message,
            details: Vec::new(),
        },
        checked_at,
        task_id: Some(task.id),
    }))
}

fn latest_checked_at(
    current: Option<chrono::DateTime<chrono::Utc>>,
    candidate: Option<chrono::DateTime<chrono::Utc>>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    match (current, candidate) {
        (Some(current), Some(candidate)) => Some(current.max(candidate)),
        (Some(current), None) => Some(current),
        (None, Some(candidate)) => Some(candidate),
        (None, None) => None,
    }
}

fn latest_task_id(
    current_task_id: Option<i64>,
    current_checked_at: Option<chrono::DateTime<chrono::Utc>>,
    candidate_task_id: Option<i64>,
    candidate_checked_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Option<i64> {
    match (
        current_task_id,
        current_checked_at,
        candidate_task_id,
        candidate_checked_at,
    ) {
        (Some(current_task_id), Some(current_at), Some(candidate_task_id), Some(candidate_at)) => {
            if candidate_at > current_at {
                Some(candidate_task_id)
            } else {
                Some(current_task_id)
            }
        }
        (None, _, Some(candidate_task_id), _) => Some(candidate_task_id),
        (Some(current_task_id), _, None, _) => Some(current_task_id),
        (Some(_current_task_id), None, Some(candidate_task_id), Some(_)) => Some(candidate_task_id),
        (current_task_id, _, _, _) => current_task_id,
    }
}

fn worst_system_health_status(
    left: AdminOverviewSystemHealthStatus,
    right: AdminOverviewSystemHealthStatus,
) -> AdminOverviewSystemHealthStatus {
    if system_health_status_rank(right) > system_health_status_rank(left) {
        right
    } else {
        left
    }
}

fn system_health_status_rank(status: AdminOverviewSystemHealthStatus) -> u8 {
    match status {
        AdminOverviewSystemHealthStatus::Healthy => 0,
        AdminOverviewSystemHealthStatus::Unknown => 1,
        AdminOverviewSystemHealthStatus::Degraded => 2,
        AdminOverviewSystemHealthStatus::Unhealthy => 3,
    }
}

fn unknown_system_health(
    task_id: Option<i64>,
    checked_at: Option<chrono::DateTime<chrono::Utc>>,
    summary: Option<String>,
) -> AdminOverviewSystemHealthSummary {
    AdminOverviewSystemHealthSummary {
        status: AdminOverviewSystemHealthStatus::Unknown,
        components: Vec::new(),
        checked_at,
        task_id,
        summary,
    }
}

/// TODO(forge-698): compile stub (lead plan Revision 14), never shipped: the overview answers
/// "unavailable" until Forge's live session counts are on the consumer.
fn todo_forge_698() -> Result<u64> {
    Err(AsterError::runtime_unavailable_retryable(
        "live session counts are unavailable until AsterForge #698",
    ))
}

#[cfg(test)]
mod tests;
