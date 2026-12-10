use super::*;
use crate::runtime::{AppState, AppStateParts};
use crate::services::ops::task::admin::{build_task_info, validate_admin_task_cleanup_status};
use crate::services::ops::task::create::create_typed_task_record;
use crate::services::ops::task::lease::{
    is_task_lease_renewal_timed_out, is_task_worker_shutdown_requested, task_lease_lost,
    task_lease_renewal_timeout,
};
use crate::services::ops::task::runtime::SystemRuntimeTaskKind;
use crate::services::ops::task::spec::SystemRuntimeTask;
use crate::services::ops::task::types::{RuntimeTaskName, RuntimeTaskPayload, RuntimeTaskResult};
use aster_forge_config::system::{ConfigSource, ConfigVisibility};
use aster_forge_tasks::{
    TaskExecutionContext, TaskLease, TaskLeaseGuard, TaskStepInfo, TaskStepStatus,
};
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::{
    task::BackgroundTaskKind, task::BackgroundTaskStatus, task::StoredTaskPayload,
};
use sea_orm::{ActiveModelTrait, Set};
use std::sync::Arc;
use std::time::Duration as StdDuration;
use tokio_util::sync::CancellationToken;

async fn test_state() -> AppState {
    let db_cfg = aster_forge_db::DatabaseConfig {
        url: "sqlite::memory:".into(),
        pool_size: 1,
        retry_count: 0,
    };
    let db = crate::db::connection::open_test_writer(&db_cfg)
        .await
        .expect("task service test database should connect");
    aster_yggdrasil_migration::Migrator::run(
        &db,
        crate::runtime::clock::system_clock(),
        &crate::runtime::test_support::client_secret_keys(),
    )
    .await
    .expect("task service test migrations should run");
    crate::services::ops::config::ensure_defaults(&db)
        .await
        .expect("task service test defaults should seed");

    let runtime_config = Arc::new(crate::config::RuntimeConfig::new());
    runtime_config
        .reload(&db)
        .await
        .expect("task service runtime config should reload");

    let test_dir = format!("/tmp/asteryggdrasil-task-service-{}", uuid::Uuid::new_v4());
    let temp_dir = format!("{test_dir}/temp");
    std::fs::create_dir_all(&temp_dir).expect("task service temp dir should exist");

    let config = Arc::new(crate::config::Config {
        server: crate::config::ServerConfig {
            temp_dir,
            ..Default::default()
        },
        database: db_cfg,
        cache: aster_forge_cache::CacheConfig {
            ..Default::default()
        },
        ..Default::default()
    });
    let cache = aster_forge_cache::create_cache(&config.cache).await;
    let texture_storage = crate::texture_storage::create_texture_store(&config.texture_storage)
        .expect("object storage should initialize");
    AppState::from_parts(AppStateParts {
        audit_writer: std::sync::Arc::new(aster_forge_audit::AuditWriter::new(db.clone())),
        db_handles: aster_forge_db::DbHandles::single(db),
        config,
        runtime_config,
        cache,
        texture_storage,
        mail_sender: aster_forge_mail::memory_sender(),
        config_sync: aster_forge_config::system::ConfigSyncRuntime::disabled_for_test(
            "aster_yggdrasil",
        ),
        metrics: aster_forge_metrics::NoopMetrics::arc(),
    })
    .expect("task service test AppState should build")
}

fn task_model(
    status: BackgroundTaskStatus,
    payload_json: StoredTaskPayload,
) -> background_task::Model {
    let now = Utc::now();
    background_task::Model {
        id: 42,
        kind: BackgroundTaskKind::SystemRuntime,
        status,
        creator_user_id: None,
        display_name: "Task".to_string(),
        dedupe_key: None,
        payload_json,
        result_json: None,
        runtime_json: None,
        steps_json: None,
        progress_current: 0,
        progress_total: 1,
        status_text: None,
        attempt_count: 0,
        max_attempts: 1,
        next_run_at: now,
        processing_token: 0,
        processing_started_at: None,
        last_heartbeat_at: None,
        lease_expires_at: None,
        started_at: None,
        finished_at: None,
        last_error: None,
        failure_can_retry: None,
        expires_at: now + Duration::hours(24),
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn admin_cleanup_rejects_non_terminal_status() {
    assert!(validate_admin_task_cleanup_status(Some(BackgroundTaskStatus::Processing)).is_err());
    assert!(validate_admin_task_cleanup_status(Some(BackgroundTaskStatus::Succeeded)).is_ok());
}

#[test]
fn lease_control_errors_are_internal_messages_only() {
    let lease = TaskLease::new(1, 2);
    let lost = task_lease_lost(lease);
    assert!(is_task_lease_lost(&lost));
    assert!(!is_task_lease_renewal_timed_out(&lost));
    assert!(!is_task_worker_shutdown_requested(&lost));
    assert_eq!(
        lost.status_code(),
        actix_web::http::StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        lost.api_error_code(),
        crate::api::error_code::AsterErrorCode::InternalServerError
    );
    assert_eq!(lost.code(), "E040");
}

#[test]
fn task_core_control_variants_map_to_exactly_one_structured_outcome() {
    use aster_forge_tasks::TaskCoreError;

    let lost = AsterError::from(TaskCoreError::LeaseLost {
        task_id: 3,
        processing_token: 4,
    });
    let timed_out = AsterError::from(TaskCoreError::LeaseRenewalTimedOut {
        task_id: 3,
        processing_token: 4,
    });
    let shutdown = AsterError::from(TaskCoreError::WorkerShutdownRequested {
        task_id: 3,
        processing_token: 4,
    });
    let cancelled = AsterError::from(TaskCoreError::CancellationRequested {
        task_id: 3,
        processing_token: 4,
    });

    let outcomes = |error: &AsterError| {
        (
            is_task_lease_lost(error),
            is_task_lease_renewal_timed_out(error),
            is_task_worker_shutdown_requested(error),
        )
    };
    assert_eq!(outcomes(&lost), (true, false, false));
    assert_eq!(outcomes(&timed_out), (false, true, false));
    assert_eq!(outcomes(&shutdown), (false, false, true));
    assert_eq!(outcomes(&cancelled), (false, false, false));
    assert_eq!(
        cancelled.task_interruption(),
        Some(crate::errors::TaskInterruption::CancellationRequested)
    );
    // The rendered Forge message is still kept for task storage and logs.
    assert!(lost.message().contains("#3"));
    assert!(timed_out.message().contains("token 4"));
}

#[test]
fn messages_that_merely_start_with_old_prefixes_are_not_control_outcomes() {
    use aster_forge_tasks::TaskCoreError;

    let impostors = [
        AsterError::internal_error("background task lease lost for task #1 with token 2"),
        AsterError::internal_error(
            "background task lease renewal timed out for task #1 with token 2",
        ),
        AsterError::internal_error(
            "background task worker shutdown requested for task #1 with token 2",
        ),
        AsterError::validation_error("background task lease lost"),
        AsterError::database_operation("background task worker shutdown requested"),
        // Non-control Forge task errors whose text reuses the prefixes stay plain internal errors.
        AsterError::from(TaskCoreError::InvalidValue(
            "background task lease lost".to_string(),
        )),
        AsterError::from(TaskCoreError::Codec(
            "background task lease renewal timed out".to_string(),
        )),
        AsterError::from(TaskCoreError::Io(
            "background task worker shutdown requested".to_string(),
        )),
    ];
    for error in &impostors {
        assert_eq!(error.task_interruption(), None, "{error:?}");
        assert!(!is_task_lease_lost(error), "{error:?}");
        assert!(!is_task_lease_renewal_timed_out(error), "{error:?}");
        assert!(!is_task_worker_shutdown_requested(error), "{error:?}");
    }
}

#[tokio::test]
async fn typed_task_create_builds_active_model_with_truncation_and_runtime_defaults() {
    let state = test_state().await;
    state
        .runtime_config()
        .apply(aster_forge_db::system_config::Model {
            id: 999,
            key: crate::config::definitions::TASK_RETENTION_HOURS
                .key()
                .to_string(),
            value: "48".to_string(),
            value_type: aster_forge_config::system::ConfigValueType::Number,
            requires_restart: false,
            is_sensitive: false,
            source: ConfigSource::System,
            visibility: ConfigVisibility::Private,
            namespace: String::new(),
            category: String::new(),
            description: String::new(),
            updated_at: Utc::now(),
            updated_by: None,
        });

    let started_at = Utc::now() - Duration::minutes(2);
    let finished_at = Utc::now();
    let result =
        RuntimeTaskResult::from_timestamps(started_at, finished_at, Some("done".to_string()), None);
    let active = TypedTaskCreate::<SystemRuntimeTask>::new(
        "x".repeat(TASK_DISPLAY_NAME_MAX_LEN + 16),
        RuntimeTaskPayload {
            task_name: RuntimeTaskName::from(SystemRuntimeTaskKind::TaskCleanup),
        },
    )
    .creator_user_id(Some(7))
    .status(BackgroundTaskStatus::Succeeded)
    .progress(5, 10)
    .status_text("s".repeat(TASK_STATUS_TEXT_MAX_LEN + 16))
    .started_at(started_at)
    .finished_at(finished_at)
    .last_error(Some("e".repeat(TASK_LAST_ERROR_MAX_LEN + 16)))
    .failure_can_retry(Some(false))
    .result(&result)
    .unwrap()
    .into_active_model(&state)
    .unwrap();

    assert_eq!(active.kind.unwrap(), BackgroundTaskKind::SystemRuntime);
    assert_eq!(active.status.unwrap(), BackgroundTaskStatus::Succeeded);
    assert_eq!(active.creator_user_id.unwrap(), Some(7));
    assert!(active.dedupe_key.unwrap().is_none());
    assert_eq!(
        active.display_name.unwrap().len(),
        TASK_DISPLAY_NAME_MAX_LEN
    );
    assert_eq!(
        active.status_text.unwrap().unwrap().chars().count(),
        TASK_STATUS_TEXT_MAX_LEN
    );
    assert_eq!(
        active.last_error.unwrap().unwrap().chars().count(),
        TASK_LAST_ERROR_MAX_LEN
    );
    assert_eq!(active.progress_current.unwrap(), 5);
    assert_eq!(active.progress_total.unwrap(), 10);
    assert_eq!(active.max_attempts.unwrap(), 1);
    assert!(active.result_json.unwrap().is_some());
    assert!(active.steps_json.unwrap().is_some());
    assert_eq!(active.started_at.unwrap(), Some(started_at));
    assert_eq!(active.finished_at.unwrap(), Some(finished_at));
    assert_eq!(active.created_at.unwrap(), started_at);
    assert_eq!(active.updated_at.unwrap(), finished_at);
    assert_eq!(
        active.expires_at.unwrap(),
        finished_at + Duration::hours(48)
    );
}

#[tokio::test]
async fn create_typed_task_record_persists_pending_task_without_creator() {
    let state = test_state().await;
    let task = create_typed_task_record::<SystemRuntimeTask>(
        &state,
        "Runtime task",
        &RuntimeTaskPayload {
            task_name: RuntimeTaskName::from(SystemRuntimeTaskKind::AuditCleanup),
        },
        None,
    )
    .await
    .unwrap();

    assert_eq!(task.kind, BackgroundTaskKind::SystemRuntime);
    assert_eq!(task.status, BackgroundTaskStatus::Pending);
    assert_eq!(task.display_name, "Runtime task");
    assert_eq!(task.max_attempts, 1);
    assert_eq!(task.steps_json.as_ref().map(AsRef::as_ref), Some("[]"));
}

#[tokio::test]
async fn insert_typed_task_record_returns_existing_row_for_dedupe_key() {
    let state = test_state().await;
    let payload = RuntimeTaskPayload {
        task_name: RuntimeTaskName::from(SystemRuntimeTaskKind::AuditCleanup),
    };
    let first = insert_typed_task_record(
        &state,
        state.writer_db(),
        TypedTaskCreate::<SystemRuntimeTask>::new("Runtime task", payload.clone())
            .dedupe_key_str("schedule:aster_yggdrasil:audit-cleanup:2026-06-26T00:00:00Z")
            .unwrap(),
    )
    .await
    .unwrap();

    let second = insert_typed_task_record(
        &state,
        state.writer_db(),
        TypedTaskCreate::<SystemRuntimeTask>::new("Runtime task duplicate", payload)
            .dedupe_key_str("schedule:aster_yggdrasil:audit-cleanup:2026-06-26T00:00:00Z")
            .unwrap(),
    )
    .await
    .unwrap();

    assert_eq!(second.id, first.id);
    assert_eq!(second.display_name, "Runtime task");
    assert_eq!(
        second.dedupe_key.as_deref(),
        Some("schedule:aster_yggdrasil:audit-cleanup:2026-06-26T00:00:00Z")
    );
}

#[tokio::test]
async fn task_info_decodes_payload_steps_result_and_retryability() {
    let state = test_state().await;
    let steps = vec![TaskStepInfo {
        key: "step".to_string(),
        title: "Step".to_string(),
        status: TaskStepStatus::Succeeded,
        progress_current: 1,
        progress_total: 1,
        detail: Some("done".to_string()),
        started_at: Some(Utc::now()),
        finished_at: Some(Utc::now()),
    }];
    let result = RuntimeTaskResult {
        duration_ms: 10,
        summary: Some("failed summary".to_string()),
        system_health: None,
    };
    let mut active: background_task::ActiveModel = task_model(
        BackgroundTaskStatus::Failed,
        spec::serialize_payload::<SystemRuntimeTask>(&RuntimeTaskPayload {
            task_name: RuntimeTaskName::from(SystemRuntimeTaskKind::TaskCleanup),
        })
        .unwrap(),
    )
    .into();
    active.id = sea_orm::ActiveValue::NotSet;
    active.display_name = Set("Failed runtime task".to_string());
    active.result_json = Set(Some(
        spec::serialize_result::<SystemRuntimeTask>(&result).unwrap(),
    ));
    active.steps_json = Set(Some(serialize_task_steps(&steps).unwrap()));
    active.progress_current = Set(3);
    active.progress_total = Set(4);
    active.failure_can_retry = Set(Some(false));
    let task = active.insert(state.writer_db()).await.unwrap();

    let info = build_task_info(task, None).unwrap();
    assert_eq!(info.progress_percent, 75);
    assert!(!info.can_retry);
    assert_eq!(info.steps.len(), 1);
    assert!(matches!(
        info.payload,
        crate::services::ops::task::types::TaskPayload::SystemRuntime(_)
    ));
    assert!(matches!(
        info.result,
        Some(crate::services::ops::task::types::TaskResult::SystemRuntime(_))
    ));

    let succeeded = task_model(
        BackgroundTaskStatus::Succeeded,
        spec::serialize_payload::<SystemRuntimeTask>(&RuntimeTaskPayload {
            task_name: RuntimeTaskName::from(SystemRuntimeTaskKind::TaskCleanup),
        })
        .unwrap(),
    );
    let mut succeeded = succeeded;
    succeeded.progress_total = 0;
    assert_eq!(
        build_task_info(succeeded, None).unwrap().progress_percent,
        100
    );
}

#[tokio::test]
async fn lease_guard_reports_lost_timeout_and_shutdown_states() {
    let lease = TaskLease::new(10, 20);
    let lost_guard = TaskLeaseGuard::new(lease, task_lease_renewal_timeout());
    let lost = AsterError::from(lost_guard.mark_lost());
    assert!(is_task_lease_lost(&lost));
    assert!(is_task_lease_lost(&AsterError::from(
        lost_guard.ensure_active().unwrap_err()
    )));

    let timeout_guard = TaskLeaseGuard::new(lease, StdDuration::ZERO);
    let timeout = AsterError::from(timeout_guard.ensure_active().unwrap_err());
    assert!(is_task_lease_renewal_timed_out(&timeout));

    let shutdown = CancellationToken::new();
    let context = TaskExecutionContext::new(lease, task_lease_renewal_timeout(), shutdown.clone());
    shutdown.cancel();
    let error = AsterError::from(context.ensure_active().unwrap_err());
    assert!(is_task_worker_shutdown_requested(&error));
}

#[tokio::test]
async fn execution_context_sleep_and_shutdown_return_shutdown_errors() {
    let shutdown = CancellationToken::new();
    let context = TaskExecutionContext::new(
        TaskLease::new(11, 22),
        task_lease_renewal_timeout(),
        shutdown.clone(),
    );
    shutdown.cancel();

    let sleep_error = context
        .sleep_or_shutdown(StdDuration::from_secs(60))
        .await
        .map_err(AsterError::from)
        .unwrap_err();
    assert!(is_task_worker_shutdown_requested(&sleep_error));

    let context = TaskExecutionContext::new(
        TaskLease::new(12, 23),
        task_lease_renewal_timeout(),
        CancellationToken::new(),
    );
    context
        .sleep_or_shutdown(StdDuration::from_millis(1))
        .await
        .unwrap();
}

#[tokio::test]
async fn temp_dir_helpers_prepare_and_cleanup_token_and_task_directories() {
    let temp_root = format!("/tmp/asteryggdrasil-task-temp-{}", uuid::Uuid::new_v4());
    let lease = TaskLease::new(123, 456);

    let token_dir = prepare_task_temp_dir_in_root(&temp_root, lease)
        .await
        .unwrap();
    assert!(tokio::fs::try_exists(&token_dir).await.unwrap());

    cleanup_task_temp_dir_for_lease_in_root(&temp_root, lease)
        .await
        .unwrap();
    assert!(!tokio::fs::try_exists(&token_dir).await.unwrap());

    let task_dir = aster_forge_utils::paths::task_temp_dir(&temp_root, lease.task_id);
    let other_token_dir =
        aster_forge_utils::paths::task_token_temp_dir(&temp_root, lease.task_id, 999);
    tokio::fs::create_dir_all(&other_token_dir).await.unwrap();
    assert!(tokio::fs::try_exists(&task_dir).await.unwrap());

    cleanup_task_temp_dir_for_task_in_root(&temp_root, lease.task_id)
        .await
        .unwrap();
    assert!(!tokio::fs::try_exists(&task_dir).await.unwrap());
}

#[test]
fn truncation_helpers_preserve_utf8_boundaries_and_limits() {
    let long_display = format!("{}{}", "a".repeat(TASK_DISPLAY_NAME_MAX_LEN), "雪");
    assert_eq!(
        truncate_display_name(&long_display).len(),
        TASK_DISPLAY_NAME_MAX_LEN
    );
    assert_eq!(
        truncate_status_text(&"雪".repeat(TASK_STATUS_TEXT_MAX_LEN + 1))
            .chars()
            .count(),
        TASK_STATUS_TEXT_MAX_LEN
    );
    assert_eq!(
        truncate_error(&"e".repeat(TASK_LAST_ERROR_MAX_LEN + 1)).len(),
        TASK_LAST_ERROR_MAX_LEN
    );
}
