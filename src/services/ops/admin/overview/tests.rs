use std::sync::Arc;

use aster_forge_runtime::{HealthComponentDetail, HealthComponentDetailValue};
use chrono::{Duration, Utc};
use sea_orm::{ActiveModelTrait, Set};

use super::{
    AdminOverviewServiceStatusKind, AdminOverviewSystemHealthStatus, RECENT_ACTIVITY_LIMIT,
    overview,
};
use crate::db::repository::{background_task_repo, minecraft_profile_repo, minecraft_texture_repo};
use crate::runtime::{AppState, test_support};
use crate::services::auth::local::{PasswordSignIn, sign_in_with_password, sign_out};
use crate::services::ops::task::types::{
    RuntimeSystemHealthComponent, RuntimeSystemHealthResult, RuntimeSystemHealthStatus,
};
use crate::services::ops::task::{
    RuntimeTaskRunOutcome, SystemRuntimeTaskKind, record_runtime_task_run,
};
use crate::services::user::account::AccountUser;
use crate::services::yggdrasil::session_flow::{self, LauncherSignIn};
use aster_forge_audit::{AuditLogCreate, AuditLogCreateOutcome};
use aster_forge_db::clock::Clock;
use aster_forge_utils::idempotency_key::IdempotencyKey;
use aster_forge_utils::time::ManualClock;
use aster_yggdrasil_model::entities::{background_task, minecraft_profile};
use aster_yggdrasil_model::types::{
    audit::AuditAction, audit::AuditEntityType, task::BackgroundTaskKind,
    task::BackgroundTaskStatus, task::StoredTaskPayload, task::StoredTaskResult, user::UserRole,
    yggdrasil::MinecraftTextureModel, yggdrasil::MinecraftTextureType,
    yggdrasil::MinecraftTextureVisibility,
};
use aster_yggdrasil_protocol::{YggdrasilAuthenticateReq, YggdrasilTokenReq};

async fn test_state() -> AppState {
    test_state_on(test_support::connect_in_memory().await).await
}

/// A state whose audit store dates rows from a manual clock, so tests store
/// entries at chosen times.
async fn audit_test_state() -> (AppState, ManualClock) {
    let audit_clock = ManualClock::new(Utc::now());
    let database =
        test_support::connect_in_memory_with_clock(Clock::new(Arc::new(audit_clock.clone()))).await;
    (test_state_on(database).await, audit_clock)
}

async fn test_state_on(database: test_support::TestDatabase) -> AppState {
    let texture_root = std::env::temp_dir().join(format!(
        "asteryggdrasil-admin-overview-{}",
        uuid::Uuid::new_v4()
    ));
    let config = Arc::new(crate::config::Config {
        texture_storage: aster_yggdrasil_texture_storage::TextureStorageConfig {
            backend: "local".to_string(),
            local_root: texture_root.to_string_lossy().to_string(),
            ..Default::default()
        },
        ..Default::default()
    });
    test_support::setup_state_with_config(database, config).await
}

async fn insert_user(state: &AppState, username: &str) -> AccountUser {
    test_support::create_account(
        state,
        username,
        &format!("{username}@example.com"),
        UserRole::User,
    )
    .await
}

async fn insert_profile(
    state: &AppState,
    user_id: i64,
    name: &str,
) -> aster_yggdrasil_model::entities::minecraft_profile::Model {
    minecraft_profile_repo::create(
        state.writer_db(),
        user_id,
        &aster_forge_utils::id::new_short_token(),
        name,
        MinecraftTextureModel::Default,
        "skin,cape",
    )
    .await
    .expect("admin overview test profile should insert")
}

async fn insert_profile_at(
    state: &AppState,
    user_id: i64,
    name: &str,
    created_at: chrono::DateTime<Utc>,
) -> aster_yggdrasil_model::entities::minecraft_profile::Model {
    minecraft_profile::ActiveModel {
        user_id: Set(user_id),
        uuid: Set(aster_forge_utils::id::new_short_token()),
        name: Set(name.to_string()),
        texture_model: Set(MinecraftTextureModel::Default),
        uploadable_textures: Set("skin,cape".to_string()),
        created_at: Set(created_at),
        updated_at: Set(created_at),
        ..Default::default()
    }
    .insert(state.writer_db())
    .await
    .expect("admin overview test dated profile should insert")
}

async fn insert_texture(state: &AppState, user_id: i64, hash: &str) {
    let blob = crate::db::repository::texture_blob_repo::create(
        state.writer_db(),
        crate::db::repository::texture_blob_repo::CreateTextureBlob {
            hash,
            storage_key: hash,
            mime_type: "image/png",
            file_size: 1,
        },
    )
    .await
    .expect("fixture blob should insert");
    let texture = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            minecraft_texture_repo::CreateMinecraftTexture {
                blob_id: blob.id,
                user_id,
                texture_type: MinecraftTextureType::Skin,
                width: 64,
                height: 64,
                texture_model: MinecraftTextureModel::Default,
                visibility: MinecraftTextureVisibility::Private,
            },
        )
        .await
    })
    .await
    .expect("admin overview test texture should insert");
    crate::db::repository::wardrobe_item_repo::create(state.writer_db(), &texture, None)
        .await
        .expect("admin overview test wardrobe entry should insert");
}

async fn insert_texture_at(
    state: &AppState,
    user_id: i64,
    hash: &str,
    created_at: chrono::DateTime<Utc>,
) {
    let blob = crate::db::repository::texture_blob_repo::create(
        state.writer_db(),
        crate::db::repository::texture_blob_repo::CreateTextureBlob {
            hash,
            storage_key: hash,
            mime_type: "image/png",
            file_size: 1,
        },
    )
    .await
    .expect("fixture blob should insert");
    let texture = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        minecraft_texture_repo::create(
            txn,
            minecraft_texture_repo::CreateMinecraftTexture {
                blob_id: blob.id,
                user_id,
                texture_type: MinecraftTextureType::Skin,
                width: 64,
                height: 64,
                texture_model: MinecraftTextureModel::Default,
                visibility: MinecraftTextureVisibility::Private,
            },
        )
        .await
    })
    .await
    .expect("admin overview test dated texture should insert");
    minecraft_texture_repo::set_created_and_updated_at(state.writer_db(), texture.id, created_at)
        .await
        .expect("admin overview test dated texture timestamp should update");
}

/// Signs `user` in to the panel with its password, as a browser does; returns the session's
/// access token.
async fn sign_in_panel(state: &AppState, user: &AccountUser) -> String {
    // A browser's connection has a client address, which the login backoff buckets by.
    let request = actix_web::test::TestRequest::default()
        .peer_addr("192.0.2.10:40000".parse().unwrap())
        .to_http_request();
    let signed_in = sign_in_with_password(
        state,
        user.username(),
        test_support::TEST_ACCOUNT_PASSWORD,
        &request,
    )
    .await
    .expect("admin overview test panel sign-in should run");
    let PasswordSignIn::SignedIn(bundle) = signed_in else {
        panic!("admin overview test panel sign-in should not back off");
    };
    bundle.access_token
}

/// Signs `user` in from a launcher (Yggdrasil `authenticate`); returns the token pair.
async fn sign_in_launcher(state: &AppState, user: &AccountUser) -> YggdrasilTokenReq {
    let request = actix_web::test::TestRequest::default().to_http_request();
    let body = YggdrasilAuthenticateReq {
        username: user.username().to_string(),
        password: test_support::TEST_ACCOUNT_PASSWORD.to_string(),
        client_token: None,
        request_user: false,
        agent: None,
    };
    let signed_in = session_flow::authenticate(state, body, &request)
        .await
        .expect("admin overview test launcher sign-in should run");
    let LauncherSignIn::Done(response) = signed_in else {
        panic!("admin overview test launcher sign-in should not back off");
    };
    YggdrasilTokenReq {
        access_token: response.access_token,
        client_token: Some(response.client_token),
    }
}

async fn insert_task(state: &AppState, status: BackgroundTaskStatus, display_name: &str) {
    let now = Utc::now();
    background_task_repo::create(
        state.writer_db(),
        background_task::ActiveModel {
            kind: Set(BackgroundTaskKind::SystemRuntime),
            status: Set(status),
            creator_user_id: Set(None),
            display_name: Set(display_name.to_string()),
            payload_json: Set(StoredTaskPayload(
                serde_json::json!({ "task_name": display_name }).to_string(),
            )),
            result_json: Set(None),
            runtime_json: Set(None),
            steps_json: Set(None),
            progress_current: Set(if status == BackgroundTaskStatus::Succeeded {
                1
            } else {
                0
            }),
            progress_total: Set(1),
            status_text: Set(None),
            attempt_count: Set(0),
            max_attempts: Set(3),
            next_run_at: Set(now),
            processing_token: Set(0),
            processing_started_at: Set((status == BackgroundTaskStatus::Processing).then_some(now)),
            last_heartbeat_at: Set(None),
            lease_expires_at: Set(None),
            started_at: Set((status == BackgroundTaskStatus::Processing).then_some(now)),
            finished_at: Set(status.is_terminal().then_some(now)),
            last_error: Set(None),
            failure_can_retry: Set(None),
            expires_at: Set(now + Duration::hours(24)),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        },
    )
    .await
    .expect("admin overview test task should insert");
}

async fn insert_system_health_task(
    state: &AppState,
    status: RuntimeSystemHealthStatus,
    components: Vec<RuntimeSystemHealthComponent>,
) -> aster_yggdrasil_model::entities::background_task::Model {
    let finished_at = Utc::now();
    let started_at = finished_at - Duration::milliseconds(250);
    record_runtime_task_run(
        state,
        SystemRuntimeTaskKind::SystemHealthCheck,
        started_at,
        finished_at,
        &RuntimeTaskRunOutcome::succeeded_with_system_health(
            Some(format!("system health is {status:?}")),
            RuntimeSystemHealthResult { status, components },
        ),
    )
    .await
    .expect("admin overview test health task should record")
    .expect("admin overview test health task should be persisted")
}

async fn insert_yggdrasil_storage_consistency_task(
    state: &AppState,
    outcome: RuntimeTaskRunOutcome,
) -> aster_yggdrasil_model::entities::background_task::Model {
    let finished_at = Utc::now();
    let started_at = finished_at - Duration::milliseconds(150);
    record_runtime_task_run(
        state,
        SystemRuntimeTaskKind::YggdrasilStorageConsistencyCheck,
        started_at,
        finished_at,
        &outcome,
    )
    .await
    .expect("admin overview test storage consistency task should record")
    .expect("admin overview test storage consistency task should persist")
}

async fn insert_invalid_system_health_task(state: &AppState) {
    let now = Utc::now();
    background_task_repo::create(
        state.writer_db(),
        background_task::ActiveModel {
            kind: Set(BackgroundTaskKind::SystemRuntime),
            status: Set(BackgroundTaskStatus::Succeeded),
            creator_user_id: Set(None),
            display_name: Set(SystemRuntimeTaskKind::SystemHealthCheck
                .display_name()
                .to_string()),
            payload_json: Set(
                crate::services::ops::task::runtime::system_runtime_payload_json(
                    SystemRuntimeTaskKind::SystemHealthCheck,
                )
                .expect("admin overview test health payload should serialize"),
            ),
            result_json: Set(Some(StoredTaskResult("{not-json".to_string()))),
            runtime_json: Set(None),
            steps_json: Set(None),
            progress_current: Set(1),
            progress_total: Set(1),
            status_text: Set(Some("latest result is unreadable".to_string())),
            attempt_count: Set(0),
            max_attempts: Set(3),
            next_run_at: Set(now),
            processing_token: Set(0),
            processing_started_at: Set(None),
            last_heartbeat_at: Set(None),
            lease_expires_at: Set(None),
            started_at: Set(Some(now - Duration::milliseconds(100))),
            finished_at: Set(Some(now)),
            last_error: Set(None),
            failure_can_retry: Set(None),
            expires_at: Set(now + Duration::hours(24)),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        },
    )
    .await
    .expect("admin overview test invalid health task should insert");
}

async fn insert_audit_log(
    state: &AppState,
    audit_clock: &ManualClock,
    id: i64,
    created_at: chrono::DateTime<Utc>,
) {
    insert_audit_log_with_action(state, audit_clock, id, AuditAction::UserLogin, created_at).await;
}

async fn insert_audit_log_with_action(
    state: &AppState,
    audit_clock: &ManualClock,
    id: i64,
    action: AuditAction,
    created_at: chrono::DateTime<Utc>,
) {
    insert_audit_row(
        state,
        audit_clock,
        created_at,
        AuditLogCreate {
            idempotency_key: IdempotencyKey::parse(&format!("overview-{id}")).unwrap(),
            user_id: 1,
            action: action.as_str().to_string(),
            entity_type: audit_entity_type_for_action(action).as_str().to_string(),
            entity_id: Some(id),
            entity_name: Some(format!("user-{id}")),
            details: Some(serde_json::json!({ "id": id }).to_string()),
            ip_address: Some("127.0.0.1".to_string()),
            user_agent: Some("admin-overview-test".to_string()),
        },
    )
    .await;
}

async fn insert_yggdrasil_audit_log(
    state: &AppState,
    audit_clock: &ManualClock,
    id: i64,
    action: AuditAction,
    user_id: i64,
    profile: Option<&aster_yggdrasil_model::entities::minecraft_profile::Model>,
    created_at: chrono::DateTime<Utc>,
) {
    let entity_id = if action == AuditAction::YggdrasilJoinServer {
        profile.map(|profile| profile.id)
    } else {
        Some(id)
    };
    let details = profile.map(|profile| {
        if action == AuditAction::YggdrasilAuthenticate {
            serde_json::json!({
                "identifier": format!("user-{user_id}"),
                "selected_profile_uuid": profile.uuid.as_str(),
                "selected_profile_name": profile.name.as_str(),
                "available_profile_count": 1,
            })
        } else {
            serde_json::json!({
                "profile_uuid": profile.uuid.as_str(),
                "profile_name": profile.name.as_str(),
            })
        }
        .to_string()
    });

    insert_audit_row(
        state,
        audit_clock,
        created_at,
        AuditLogCreate {
            idempotency_key: IdempotencyKey::parse(&format!("overview-{id}")).unwrap(),
            user_id,
            action: action.as_str().to_string(),
            entity_type: audit_entity_type_for_action(action).as_str().to_string(),
            entity_id,
            entity_name: profile.map(|profile| profile.name.clone()),
            details,
            ip_address: Some("127.0.0.1".to_string()),
            user_agent: Some("admin-overview-test".to_string()),
        },
    )
    .await;
}

/// Stores one audit row dated `created_at` through the audit store.
async fn insert_audit_row(
    state: &AppState,
    audit_clock: &ManualClock,
    created_at: chrono::DateTime<Utc>,
    request: AuditLogCreate,
) {
    audit_clock.set(created_at);
    let outcome = aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        state
            .audit_store()
            .create_in(txn, request)
            .await
            .map_err(crate::errors::AsterError::from)
    })
    .await
    .expect("admin overview test audit log should insert");
    assert!(
        matches!(outcome, AuditLogCreateOutcome::Created(_)),
        "admin overview test audit log should be a new row"
    );
}

fn audit_entity_type_for_action(action: AuditAction) -> AuditEntityType {
    match action {
        AuditAction::YggdrasilJoinServer => AuditEntityType::YggdrasilSession,
        AuditAction::YggdrasilAuthenticate
        | AuditAction::YggdrasilRefreshToken
        | AuditAction::YggdrasilInvalidateToken
        | AuditAction::YggdrasilSignout => AuditEntityType::YggdrasilToken,
        _ => AuditEntityType::User,
    }
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_counts_existing_domain_records() {
    let state = test_state().await;
    let user = insert_user(&state, "overview-user").await;
    insert_profile(&state, user.id(), "OverviewPlayer").await;
    insert_texture(&state, user.id(), "overview-texture.png").await;
    sign_in_panel(&state, &user).await;
    sign_in_launcher(&state, &user).await;

    let response = overview(&state).await.unwrap();

    assert_eq!(response.summary.total_users, 1);
    assert_eq!(response.summary.minecraft_profile_count, 1);
    assert_eq!(response.summary.texture_count, 1);
    assert_eq!(response.summary.active_session_count, 1);
    assert_eq!(response.summary.active_yggdrasil_token_count, 1);
    assert!(
        response
            .services
            .iter()
            .any(|service| service.key == "database")
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_returns_zero_counts_for_empty_instance() {
    let state = test_state().await;

    let response = overview(&state).await.unwrap();

    assert_eq!(response.summary.total_users, 0);
    assert_eq!(response.summary.minecraft_profile_count, 0);
    assert_eq!(response.summary.texture_count, 0);
    assert_eq!(response.summary.active_session_count, 0);
    assert_eq!(response.summary.active_yggdrasil_token_count, 0);
    assert_eq!(response.summary.processing_task_count, 0);
    assert_eq!(response.summary.pending_task_count, 0);
    assert!(response.recent_activity.is_empty());
    assert_eq!(response.activity_trend.len(), 7);
    assert!(
        response
            .activity_trend
            .iter()
            .all(|point| point.active_users == 0
                && point.active_players == 0
                && point.new_textures == 0
                && point.yggdrasil_api_calls == 0)
    );
    assert!(
        response
            .services
            .iter()
            .all(|service| service.status == AdminOverviewServiceStatusKind::Ok)
    );
    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Unknown
    );
    assert!(response.system_health.components.is_empty());
    assert_eq!(response.system_health.task_id, None);
    assert_eq!(response.system_health.checked_at, None);
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_returns_seven_day_activity_trend_by_utc_day() {
    let (state, audit_clock) = audit_test_state().await;
    let today = Utc::now().date_naive();
    let today_start = today.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let two_days_ago = today_start - Duration::days(2);
    let outside_window = today_start - Duration::days(8);

    let old_user = insert_user(&state, "trend-old-user").await;
    let today_user = insert_user(&state, "trend-today-user").await;
    let _outside_user = insert_user(&state, "trend-outside").await;
    let old_profile =
        insert_profile_at(&state, old_user.id(), "TrendOldProfile", two_days_ago).await;
    let today_profile =
        insert_profile_at(&state, today_user.id(), "TrendTodayProfile", today_start).await;
    insert_texture_at(&state, old_user.id(), "trend-old-texture.png", two_days_ago).await;
    insert_texture_at(
        &state,
        today_user.id(),
        "trend-today-texture.png",
        today_start,
    )
    .await;
    insert_yggdrasil_audit_log(
        &state,
        &audit_clock,
        900,
        AuditAction::YggdrasilAuthenticate,
        old_user.id(),
        Some(&old_profile),
        two_days_ago,
    )
    .await;
    insert_yggdrasil_audit_log(
        &state,
        &audit_clock,
        901,
        AuditAction::YggdrasilJoinServer,
        today_user.id(),
        Some(&today_profile),
        today_start,
    )
    .await;
    insert_yggdrasil_audit_log(
        &state,
        &audit_clock,
        904,
        AuditAction::YggdrasilRefreshToken,
        today_user.id(),
        Some(&today_profile),
        today_start + Duration::minutes(10),
    )
    .await;
    insert_yggdrasil_audit_log(
        &state,
        &audit_clock,
        902,
        AuditAction::YggdrasilRefreshToken,
        old_user.id(),
        Some(&old_profile),
        outside_window,
    )
    .await;
    insert_audit_log(&state, &audit_clock, 903, today_start).await;

    let response = overview(&state).await.unwrap();
    let dates = response
        .activity_trend
        .iter()
        .map(|point| point.date.as_str())
        .collect::<Vec<_>>();
    let two_days_ago_key = (today - Duration::days(2)).format("%Y-%m-%d").to_string();
    let today_key = today.format("%Y-%m-%d").to_string();
    let old_point = response
        .activity_trend
        .iter()
        .find(|point| point.date == two_days_ago_key)
        .expect("two days ago trend point should be present");
    let today_point = response
        .activity_trend
        .iter()
        .find(|point| point.date == today_key)
        .expect("today trend point should be present");

    assert_eq!(response.activity_trend.len(), 7);
    assert!(dates.windows(2).all(|window| window[0] < window[1]));
    assert_eq!(old_point.active_users, 1);
    assert_eq!(old_point.active_players, 1);
    assert_eq!(old_point.new_textures, 1);
    assert_eq!(old_point.yggdrasil_api_calls, 1);
    assert_eq!(today_point.active_users, 2);
    assert_eq!(today_point.active_players, 1);
    assert_eq!(today_point.new_textures, 1);
    assert_eq!(today_point.yggdrasil_api_calls, 2);
    assert_eq!(
        response
            .activity_trend
            .iter()
            .map(|point| point.active_users)
            .sum::<u64>(),
        3
    );
    assert_eq!(
        response
            .activity_trend
            .iter()
            .map(|point| point.yggdrasil_api_calls)
            .sum::<u64>(),
        3
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_reports_latest_healthy_system_health_check() {
    let state = test_state().await;
    let task = insert_system_health_task(
        &state,
        RuntimeSystemHealthStatus::Healthy,
        vec![RuntimeSystemHealthComponent {
            name: "database".to_string(),
            status: RuntimeSystemHealthStatus::Healthy,
            message: "database check passed".to_string(),
            details: Vec::new(),
        }],
    )
    .await;

    let response = overview(&state).await.unwrap();

    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Healthy
    );
    assert_eq!(response.system_health.task_id, Some(task.id));
    assert!(response.system_health.checked_at.is_some());
    assert_eq!(response.system_health.components.len(), 1);
    assert_eq!(response.system_health.components[0].name, "database");
    assert_eq!(
        response.system_health.components[0].status,
        AdminOverviewSystemHealthStatus::Healthy
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_merges_healthy_yggdrasil_storage_consistency_observation() {
    let state = test_state().await;
    insert_system_health_task(
        &state,
        RuntimeSystemHealthStatus::Healthy,
        vec![RuntimeSystemHealthComponent {
            name: "database".to_string(),
            status: RuntimeSystemHealthStatus::Healthy,
            message: "database check passed".to_string(),
            details: Vec::new(),
        }],
    )
    .await;
    insert_yggdrasil_storage_consistency_task(
        &state,
        RuntimeTaskRunOutcome::succeeded(Some("checked 3 object storage records".to_string())),
    )
    .await;

    let response = overview(&state).await.unwrap();
    let storage = response
        .system_health
        .components
        .iter()
        .find(|component| component.name == "yggdrasil_storage_consistency")
        .expect("storage consistency observation should be included");

    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Healthy
    );
    assert!(response.system_health.task_id.is_some());
    assert_eq!(storage.status, AdminOverviewSystemHealthStatus::Healthy);
    assert_eq!(storage.message, "checked 3 object storage records");
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_merges_failed_yggdrasil_storage_consistency_observation() {
    let state = test_state().await;
    insert_system_health_task(
        &state,
        RuntimeSystemHealthStatus::Healthy,
        vec![RuntimeSystemHealthComponent {
            name: "database".to_string(),
            status: RuntimeSystemHealthStatus::Healthy,
            message: "database check passed".to_string(),
            details: Vec::new(),
        }],
    )
    .await;
    insert_yggdrasil_storage_consistency_task(
        &state,
        RuntimeTaskRunOutcome::failed(
            Some("checked 5, missing 1, hash/key mismatched 1 texture blobs".to_string()),
            "checked 5, missing 1, hash/key mismatched 1 texture blobs",
        ),
    )
    .await;

    let response = overview(&state).await.unwrap();
    let storage = response
        .system_health
        .components
        .iter()
        .find(|component| component.name == "yggdrasil_storage_consistency")
        .expect("storage consistency observation should be included");

    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Unhealthy
    );
    assert_eq!(storage.status, AdminOverviewSystemHealthStatus::Unhealthy);
    assert_eq!(
        storage.message,
        "checked 5, missing 1, hash/key mismatched 1 texture blobs"
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_reports_degraded_and_unhealthy_components() {
    let state = test_state().await;
    insert_system_health_task(
        &state,
        RuntimeSystemHealthStatus::Degraded,
        vec![
            RuntimeSystemHealthComponent {
                name: "database".to_string(),
                status: RuntimeSystemHealthStatus::Healthy,
                message: "database check passed".to_string(),
                details: Vec::new(),
            },
            RuntimeSystemHealthComponent {
                name: "cache".to_string(),
                status: RuntimeSystemHealthStatus::Degraded,
                message: "cache backend is unavailable; using fallback".to_string(),
                details: vec![HealthComponentDetail::new("active_backend", "memory")],
            },
        ],
    )
    .await;

    let response = overview(&state).await.unwrap();

    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Degraded
    );
    let cache = response
        .system_health
        .components
        .iter()
        .find(|component| component.name == "cache")
        .expect("cache component should be included");
    assert_eq!(cache.status, AdminOverviewSystemHealthStatus::Degraded);
    assert_eq!(
        cache.message,
        "cache backend is unavailable; using fallback"
    );
    assert_eq!(cache.details.len(), 1);
    assert_eq!(cache.details[0].key, "active_backend");
    assert_eq!(
        cache.details[0].value,
        HealthComponentDetailValue::Text("memory".to_string())
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_reports_unhealthy_system_health_check() {
    let state = test_state().await;
    insert_system_health_task(
        &state,
        RuntimeSystemHealthStatus::Unhealthy,
        vec![RuntimeSystemHealthComponent {
            name: "background_tasks".to_string(),
            status: RuntimeSystemHealthStatus::Unhealthy,
            message: "dispatcher has not reported recently".to_string(),
            details: Vec::new(),
        }],
    )
    .await;

    let response = overview(&state).await.unwrap();

    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Unhealthy
    );
    assert_eq!(
        response.system_health.components[0].status,
        AdminOverviewSystemHealthStatus::Unhealthy
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_keeps_loading_when_system_health_result_is_invalid() {
    let state = test_state().await;
    insert_invalid_system_health_task(&state).await;

    let response = overview(&state).await.unwrap();

    assert_eq!(
        response.system_health.status,
        AdminOverviewSystemHealthStatus::Unknown
    );
    assert!(response.system_health.task_id.is_some());
    assert!(response.system_health.checked_at.is_some());
    assert_eq!(
        response.system_health.summary.as_deref(),
        Some("latest result is unreadable")
    );
    assert!(response.system_health.components.is_empty());
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_counts_only_live_sessions() {
    let (state, clock) = audit_test_state().await;
    let user = insert_user(&state, "auth-boundary").await;

    // Sessions issued now expire once the clock passes the longest lifetime a setting allows.
    sign_in_panel(&state, &user).await;
    sign_in_launcher(&state, &user).await;
    clock.advance(Duration::days(400));

    sign_in_panel(&state, &user).await;
    let signed_out = sign_in_panel(&state, &user).await;
    let request = actix_web::test::TestRequest::default().to_http_request();
    assert!(
        sign_out(&state, &signed_out, &request).await.unwrap(),
        "the second panel session should sign out"
    );

    sign_in_launcher(&state, &user).await;
    let invalidated = sign_in_launcher(&state, &user).await;
    session_flow::invalidate(&state, invalidated)
        .await
        .expect("the second launcher session should be invalidated");

    let response = overview(&state).await.unwrap();

    assert_eq!(response.summary.active_session_count, 1);
    assert_eq!(response.summary.active_yggdrasil_token_count, 1);
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_reports_task_counts_and_warning_only_for_pending_or_retry_tasks() {
    let state = test_state().await;
    insert_task(&state, BackgroundTaskStatus::Processing, "processing").await;
    insert_task(&state, BackgroundTaskStatus::Pending, "pending").await;
    insert_task(&state, BackgroundTaskStatus::Retry, "retry").await;
    insert_task(&state, BackgroundTaskStatus::Succeeded, "succeeded").await;
    insert_task(&state, BackgroundTaskStatus::Failed, "failed").await;

    let response = overview(&state).await.unwrap();
    let task_service = response
        .services
        .iter()
        .find(|service| service.key == "background_tasks")
        .expect("background task status should be present");

    assert_eq!(response.summary.processing_task_count, 1);
    assert_eq!(response.summary.pending_task_count, 2);
    assert_eq!(task_service.status, AdminOverviewServiceStatusKind::Warning);
    assert_eq!(
        task_service.metric.as_deref(),
        Some("1 processing / 2 queued")
    );
}

#[tokio::test]
#[ignore = "TODO(forge-698): the live session counts are a stub until AsterForge #698"]
async fn overview_limits_recent_activity_to_latest_entries() {
    let (state, audit_clock) = audit_test_state().await;
    let base = Utc::now() - Duration::minutes(30);
    for index in 0..(RECENT_ACTIVITY_LIMIT + 3) {
        let index = i64::try_from(index).unwrap();
        insert_audit_log(&state, &audit_clock, index, base + Duration::seconds(index)).await;
    }

    let response = overview(&state).await.unwrap();

    assert_eq!(
        response.recent_activity.len(),
        aster_forge_utils::numbers::u64_to_usize(
            RECENT_ACTIVITY_LIMIT,
            "recent activity test limit"
        )
        .unwrap()
    );
    assert_eq!(response.recent_activity[0].entity_id, Some(8));
    assert_eq!(response.recent_activity[5].entity_id, Some(3));
}
