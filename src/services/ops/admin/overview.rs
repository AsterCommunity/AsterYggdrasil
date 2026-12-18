//! Administrator overview aggregation.

use aster_forge_db::clock::WaitBound;
use serde::Serialize;
#[cfg(all(debug_assertions, feature = "openapi"))]
use utoipa::ToSchema;

use crate::db::repository::{minecraft_profile_repo, minecraft_texture_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::runtime::tasks::{SYSTEM_HEALTH_CHECK, YGGDRASIL_STORAGE_CONSISTENCY_CHECK};
use crate::services::ops::audit::{self, AuditLogEntry};
use crate::services::ops::health::{self, SystemInfoResponse};
use aster_forge_auth::sessions::SessionCredential;
use aster_forge_tasks::{
    ScheduledHealth, ScheduledSeverity, ScheduledTaskStatus, TaskFilter, TaskStatus,
};
use aster_yggdrasil_model::types::audit::AuditAction;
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
    AuditAction::UserEmailProven,
    AuditAction::UserRequestPasswordReset,
    AuditAction::UserConfirmPasswordReset,
    AuditAction::UserUpdateProfile,
    AuditAction::UserPasskeyRegister,
    AuditAction::UserPasskeyRename,
    AuditAction::UserPasskeyDelete,
    AuditAction::UserPasskeyLogin,
    AuditAction::UserReverify,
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

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// One scheduled check's verdict for the overview health panel.
pub struct AdminOverviewSystemHealthComponent {
    /// Stable check identifier (`system_health_check`, `yggdrasil_storage_consistency`).
    pub name: String,
    /// Verdict for this component.
    pub status: AdminOverviewSystemHealthStatus,
    /// Human-readable explanation of the verdict.
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(ToSchema))]
/// Latest known system health for the overview panel, sourced from the run
/// status of the scheduled health check and storage consistency check rather
/// than a live probe.
pub struct AdminOverviewSystemHealthSummary {
    /// Worst verdict across all reported components.
    pub status: AdminOverviewSystemHealthStatus,
    /// One verdict per scheduled check that has run.
    pub components: Vec<AdminOverviewSystemHealthComponent>,
    /// When the sourced report was produced (UTC); absent when no check has
    /// run yet.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = Option<String>))]
    pub checked_at: Option<chrono::DateTime<chrono::Utc>>,
    /// The failing health check's report, when it fails.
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

/// How many of the product's tasks are in one of `statuses`.
async fn count_tasks(state: &AppState, statuses: &[TaskStatus]) -> Result<u64> {
    let filter = TaskFilter {
        statuses,
        ..TaskFilter::default()
    };
    Ok(state.task_queue().count(&filter).await?)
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
    // Forge counts the sessions it would accept now (AsterForge#705): revoked, expired and
    // stale ones, and those of accounts that may not sign in, are left out.
    let sessions = state.accounts.sessions();
    let active_session_count = sessions
        .count_live_in(state.reader_db(), SessionCredential::Browser)
        .await?;
    let active_yggdrasil_token_count = sessions
        .count_live_in(state.reader_db(), SessionCredential::Bearer)
        .await?;
    let processing_task_count = count_tasks(state, &[TaskStatus::Processing]).await?;
    let pending_task_count = count_tasks(state, &[TaskStatus::Pending, TaskStatus::Retry]).await?;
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
    // No lock: a plain read that waits for no row lock.
    let today = state.clock().now_unlocked(WaitBound::NoLock)?.date_naive();
    let audit_store = state.audit_store();
    let user_actions = action_wire_values(USER_ACTIVITY_ACTIONS);
    let yggdrasil_actions = action_wire_values(YGGDRASIL_ACTIVITY_ACTIONS);
    let mut points = Vec::new();

    for day_offset in (0..ACTIVITY_TREND_DAYS).rev() {
        // checked because chrono's addition/subtraction panics on date overflow.
        let day = today
            .checked_sub_signed(chrono::Duration::days(day_offset))
            .ok_or_else(|| AsterError::internal_error("trend day out of representable range"))?;
        let start = day
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| AsterError::internal_error("midnight should be valid"))?
            .and_utc();
        let end = start
            .checked_add_signed(chrono::Duration::days(1))
            .ok_or_else(|| AsterError::internal_error("trend day out of representable range"))?;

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
    let statuses = state
        .scheduled_task_store()
        .statuses(&crate::config::PRODUCT_NAMESPACE)
        .await?;
    let status_of = |name: aster_forge_tasks::ScheduledTaskName| {
        statuses
            .iter()
            .find(|status| status.name == name.as_str() && status.last_run_at.is_some())
    };
    let core = status_of(SYSTEM_HEALTH_CHECK);
    let mut summary = AdminOverviewSystemHealthSummary {
        status: core.map_or(AdminOverviewSystemHealthStatus::Unknown, verdict),
        components: Vec::new(),
        checked_at: None,
        summary: core.and_then(|status| status.last_error.clone()),
    };
    for (name, status) in [
        ("system_health_check", core),
        (
            "yggdrasil_storage_consistency",
            status_of(YGGDRASIL_STORAGE_CONSISTENCY_CHECK),
        ),
    ] {
        let Some(status) = status else { continue };
        let component_status = verdict(status);
        summary.status = worst_system_health_status(summary.status, component_status);
        summary.checked_at = latest_checked_at(summary.checked_at, status.last_run_at);
        summary.components.push(AdminOverviewSystemHealthComponent {
            name: name.to_string(),
            status: component_status,
            message: status
                .last_error
                .clone()
                .or_else(|| status.last_summary.clone())
                .unwrap_or_else(|| status.display_name.clone()),
        });
    }
    Ok(summary)
}

/// A scheduled check's verdict from its last run: healthy unless failing, degraded or unhealthy
/// by the last failing run's severity.
fn verdict(status: &ScheduledTaskStatus) -> AdminOverviewSystemHealthStatus {
    match status.state.health {
        ScheduledHealth::Healthy => AdminOverviewSystemHealthStatus::Healthy,
        ScheduledHealth::Failing {
            severity: ScheduledSeverity::Degraded,
            ..
        } => AdminOverviewSystemHealthStatus::Degraded,
        ScheduledHealth::Failing {
            severity: ScheduledSeverity::Failed,
            ..
        } => AdminOverviewSystemHealthStatus::Unhealthy,
    }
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

#[cfg(test)]
mod tests;
