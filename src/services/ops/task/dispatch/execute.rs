use super::super::{TASK_ROW_WRITERS, task_expiration_from, truncate_error};
use crate::db::repository::background_task_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{AppState, TaskRuntimeState};
use crate::services::ops::task::{
    registry,
    steps::{parse_task_steps_json, serialize_task_steps},
};
use aster_forge_tasks::{LeaseTtl, TaskHeartbeatOutcome, TaskLease, mark_active_step_failed};
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::task::{BackgroundTaskKind, BackgroundTaskStatus};

#[derive(Clone)]
pub(super) struct BackgroundTaskExecutionStore {
    pub state: AppState,
}

impl BackgroundTaskExecutionStore {
    /// The task's latest steps with its active step marked failed at `now`, the reading that
    /// dates the failure or retry. `None` when the task has no steps or they cannot be read.
    async fn failed_steps_json(
        &self,
        task_id: i64,
        display_error: &str,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Option<String> {
        let latest = background_task_repo::find_by_id(self.state.writer_db(), task_id)
            .await
            .ok()?;
        let mut steps =
            parse_task_steps_json(latest.steps_json.as_ref().map(|raw| raw.as_ref())).ok()?;
        if steps.is_empty() {
            return None;
        }
        mark_active_step_failed(&mut steps, Some(display_error), now);
        serialize_task_steps(&steps).ok().map(Into::into)
    }
}

#[async_trait::async_trait]
impl aster_forge_tasks::TaskHeartbeatStore for BackgroundTaskExecutionStore {
    type Error = AsterError;

    async fn touch_task_heartbeat(
        &self,
        lease: TaskLease,
        lease_ttl: LeaseTtl,
    ) -> std::result::Result<TaskHeartbeatOutcome, AsterError> {
        let now = crate::runtime::clock::fenced_write_time(self.state.clock(), TASK_ROW_WRITERS)?;
        let renewed = background_task_repo::touch_heartbeat(
            self.state.writer_db(),
            lease.task_id,
            lease.processing_token,
            now,
            lease_ttl.expires_at(now),
        )
        .await?;
        Ok(TaskHeartbeatOutcome::from(renewed))
    }
}

#[async_trait::async_trait]
impl aster_forge_tasks::ClaimedTaskExecutionStore<background_task::Model, BackgroundTaskKind>
    for BackgroundTaskExecutionStore
{
    async fn process_task(
        &self,
        task: &background_task::Model,
        context: aster_forge_tasks::TaskExecutionContext,
    ) -> Result<()> {
        registry::process_task(&self.state, task, context).await
    }

    /// Confirms that the task body persisted its terminal success for this
    /// exact lease. Task bodies write `Succeeded` through the repo during
    /// execution, so this validates the row carries that state under the
    /// current processing token.
    async fn confirm_task_succeeded(
        &self,
        _task: &background_task::Model,
        lease: TaskLease,
    ) -> Result<bool> {
        let current = background_task_repo::find_by_id(self.state.writer_db(), lease.task_id)
            .await
            .ok();
        match current {
            Some(current) => Ok(current.processing_token == lease.processing_token
                && current.status == BackgroundTaskStatus::Succeeded),
            None => Ok(false),
        }
    }

    fn is_lease_lost_error(&self, error: &AsterError) -> bool {
        super::super::is_task_lease_lost(error)
    }

    fn is_lease_renewal_timed_out_error(&self, error: &AsterError) -> bool {
        super::super::is_task_lease_renewal_timed_out(error)
    }

    fn is_worker_shutdown_requested_error(&self, error: &AsterError) -> bool {
        super::super::is_task_worker_shutdown_requested(error)
    }

    fn is_cancellation_requested_error(&self, _error: &AsterError) -> bool {
        // The product has no user-facing task cancellation yet.
        false
    }

    async fn cancel_task_if_requested(
        &self,
        _task: &background_task::Model,
        _lease: TaskLease,
    ) -> Result<bool> {
        // No cancellation requests can exist without the cancellation feature.
        Ok(false)
    }

    fn retry_class(
        &self,
        task: &background_task::Model,
        error: &AsterError,
    ) -> aster_forge_tasks::TaskRetryClass {
        registry::task_retry_class(task.kind, error)
    }

    fn storage_error(&self, error: &AsterError) -> String {
        truncate_error(error.message())
    }

    fn display_error(&self, storage_error: &str) -> String {
        storage_error.to_string()
    }

    async fn mark_task_failed(
        &self,
        task: &background_task::Model,
        lease: TaskLease,
        failure: aster_forge_tasks::TaskPermanentFailure<'_>,
    ) -> Result<bool> {
        // One reading dates the failure, its retention expiry and the failed step.
        let now = crate::runtime::clock::fenced_write_time(self.state.clock(), TASK_ROW_WRITERS)?;
        let failed_steps_json = self
            .failed_steps_json(task.id, failure.display_error, now)
            .await;
        background_task_repo::mark_failed(
            self.state.writer_db(),
            background_task_repo::TaskFailureUpdate {
                id: task.id,
                processing_token: lease.processing_token,
                attempt_count: failure.attempt_count,
                last_error: failure.storage_error,
                finished_at: now,
                expires_at: task_expiration_from(&self.state, now),
                steps_json: failed_steps_json.as_deref(),
                failure_can_retry: failure.failure_can_retry,
            },
        )
        .await
    }

    async fn mark_task_retry(
        &self,
        task: &background_task::Model,
        lease: TaskLease,
        retry: aster_forge_tasks::TaskRetryUpdate<'_>,
    ) -> Result<bool> {
        // One reading dates the retry, its due time and the failed step.
        let now = crate::runtime::clock::fenced_write_time(self.state.clock(), TASK_ROW_WRITERS)?;
        let failed_steps_json = self
            .failed_steps_json(task.id, retry.display_error, now)
            .await;
        background_task_repo::mark_retry(
            self.state.writer_db(),
            now,
            task.id,
            lease.processing_token,
            retry.attempt_count,
            retry.retry_at(now),
            retry.storage_error,
            failed_steps_json.as_deref(),
        )
        .await
    }

    async fn release_task_for_shutdown(
        &self,
        task: &background_task::Model,
        lease: TaskLease,
    ) -> Result<bool> {
        background_task_repo::release_processing(
            self.state.writer_db(),
            task.id,
            lease.processing_token,
            crate::runtime::clock::fenced_write_time(self.state.clock(), TASK_ROW_WRITERS)?,
            BackgroundTaskStatus::Retry,
        )
        .await
    }

    fn record_task_transition(&self, task: &background_task::Model, status: &'static str) {
        self.state
            .metrics()
            .record_background_task_transition(task.kind.as_str(), status);
    }

    fn wake_dispatcher(&self) {
        self.state.wake_background_task_dispatcher();
    }
}

#[cfg(test)]
mod tests {
    use crate::runtime::test_support::wall_now;
    use std::sync::Arc;

    use aster_forge_tasks::{ClaimedTaskExecutionStore, TaskLease};
    use chrono::Duration;
    use sea_orm::{ActiveModelTrait, EntityTrait, Set};

    use super::BackgroundTaskExecutionStore;
    use crate::runtime::AppState;
    use aster_yggdrasil_model::entities::background_task;
    use aster_yggdrasil_model::types::{
        task::BackgroundTaskKind, task::BackgroundTaskStatus, task::StoredTaskPayload,
    };
    async fn test_state() -> AppState {
        let test_db = crate::runtime::test_support::memory_database().await;
        crate::services::ops::config::ensure_defaults(&test_db.stores.system_config)
            .await
            .expect("system config defaults should be installed");
        crate::runtime::test_support::setup_state_with_config(
            test_db,
            Arc::new(crate::config::Config::default()),
        )
        .await
    }

    #[tokio::test]
    async fn shutdown_release_returns_processing_task_to_retry_without_failure_update() {
        let state = test_state().await;
        let now = wall_now();
        let task = background_task::ActiveModel {
            kind: Set(BackgroundTaskKind::SystemRuntime),
            status: Set(BackgroundTaskStatus::Processing),
            creator_user_id: Set(None),
            display_name: Set("Shutdown release task".to_string()),
            payload_json: Set(StoredTaskPayload(
                serde_json::json!({ "task_name": "task-cleanup" }).to_string(),
            )),
            result_json: Set(None),
            runtime_json: Set(None),
            steps_json: Set(None),
            progress_current: Set(0),
            progress_total: Set(1),
            status_text: Set(Some("in progress".to_string())),
            attempt_count: Set(2),
            max_attempts: Set(3),
            next_run_at: Set(now - Duration::seconds(30)),
            processing_token: Set(7),
            processing_started_at: Set(Some(now - Duration::seconds(20))),
            last_heartbeat_at: Set(Some(now - Duration::seconds(5))),
            lease_expires_at: Set(Some(now + Duration::seconds(30))),
            started_at: Set(Some(now - Duration::seconds(20))),
            finished_at: Set(None),
            last_error: Set(Some("previous failure".to_string())),
            failure_can_retry: Set(Some(true)),
            expires_at: Set(now + Duration::hours(24)),
            created_at: Set(now - Duration::hours(1)),
            updated_at: Set(now - Duration::seconds(5)),
            ..Default::default()
        }
        .insert(state.writer_db())
        .await
        .expect("processing task should insert");

        let store = BackgroundTaskExecutionStore {
            state: state.clone(),
        };
        store
            .release_task_for_shutdown(&task, TaskLease::new(task.id, 7))
            .await
            .expect("shutdown release should succeed");

        let released = background_task::Entity::find_by_id(task.id)
            .one(state.reader_db())
            .await
            .expect("released task should query")
            .expect("released task should exist");
        assert_eq!(released.status, BackgroundTaskStatus::Retry);
        assert_eq!(released.processing_token, 7);
        assert_eq!(released.attempt_count, 2);
        assert_eq!(released.last_error.as_deref(), Some("previous failure"));
        assert_eq!(released.failure_can_retry, Some(true));
        assert_eq!(released.status_text, None);
        assert_eq!(released.processing_started_at, None);
        assert_eq!(released.last_heartbeat_at, None);
        assert_eq!(released.lease_expires_at, None);
        assert_eq!(released.finished_at, None);
    }
}
