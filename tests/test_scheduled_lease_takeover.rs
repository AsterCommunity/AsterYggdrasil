//! Standby takeover of the leased scheduled maintenance group: when the
//! lease-holding instance dies, a standby instance must claim the lease after
//! expiry and keep executing scheduled maintenance tasks. Queue consumers are
//! unaffected by design (they never touch the runtime lease); the queued-task
//! claim at the end pins that boundary.

use aster_forge_utils::time::{Clock, SystemClock};
use std::time::Duration;

use actix_web::web;
use aster_forge_tasks::TaskRuntimeStatus;
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_yggdrasil::runtime::AppState;
use aster_yggdrasil::services::ops::task::{RuntimeTaskRunOutcome, SystemRuntimeTaskKind};
use chrono::Utc;
use common::setup;
use sea_orm::ConnectionTrait;
use tokio_util::sync::CancellationToken;

mod common;

const NAMESPACE: ReverseDns = aster_yggdrasil::components::PRODUCT_NAMESPACE;
const LEASE_ID: ReverseDns = aster_yggdrasil::components::BACKGROUND_TASKS_LEASE_ID;
const LEASE_TTL: Duration = Duration::from_secs(2);
const RENEW_INTERVAL: Duration = Duration::from_millis(500);
const STANDBY_RETRY: Duration = Duration::from_millis(250);

/// Runs one instance's scheduled group. `runtime_id` is the instance's
/// identity: two groups over one state stand for two processes only with
/// distinct ids.
fn spawn_group(
    state: web::Data<AppState>,
    runtime_id: aster_forge_utils::id::RuntimeId,
    status: TaskRuntimeStatus,
    stop: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let config = aster_forge_tasks::LeasedScheduledRuntimeConfig::new(
        NAMESPACE,
        LEASE_ID,
        runtime_id,
        state.forge_stores.runtime_leases.clone(),
        state.forge_stores.scheduled_tasks.clone(),
        state.clock.clone(),
        state.clone(),
        |panic_message| {
            RuntimeTaskRunOutcome::failed(Some("Task panicked".to_string()), panic_message)
        },
        record_scheduled_outcome,
    )
    .status(status)
    .claim_ttl(Duration::from_secs(2))
    .lease_ttl(LEASE_TTL)
    .lease_renew_interval(RENEW_INTERVAL)
    .lease_standby_retry_interval(STANDBY_RETRY);

    tokio::spawn(async move {
        config
            .run(stop, |runtime| {
                runtime.scheduled(
                    SystemRuntimeTaskKind::TaskCleanup,
                    |_state| Duration::from_millis(400),
                    None,
                    run_task_cleanup_body,
                );
            })
            .await;
    })
}

async fn record_scheduled_outcome(
    state: web::Data<AppState>,
    name: SystemRuntimeTaskKind,
    claim: aster_forge_tasks::ScheduledTaskClaim,
    started_at: chrono::DateTime<Utc>,
    finished_at: chrono::DateTime<Utc>,
    outcome: RuntimeTaskRunOutcome,
) {
    if let Err(error) = aster_yggdrasil::services::ops::task::record_scheduled_runtime_task_run(
        state.get_ref(),
        name,
        claim.scheduled_at,
        started_at,
        finished_at,
        &outcome,
    )
    .await
    {
        tracing::warn!("failed to record scheduled task run: {error}");
    }
}

async fn run_task_cleanup_body(state: web::Data<AppState>) -> RuntimeTaskRunOutcome {
    match aster_yggdrasil::services::ops::task::cleanup_expired(state.get_ref()).await {
        Ok(cleaned) if cleaned > 0 => {
            RuntimeTaskRunOutcome::succeeded(Some(format!("cleaned {cleaned} artifacts")))
        }
        Ok(_) => RuntimeTaskRunOutcome::quiet(),
        Err(error) => RuntimeTaskRunOutcome::failed(
            Some("Task cleanup failed".to_string()),
            error.to_string(),
        ),
    }
}

/// The live holder of the lease, through Forge's lease store: `None` once the
/// lease expired or was released.
async fn lease_owner_and_expiry(state: &AppState) -> Option<(String, chrono::DateTime<Utc>)> {
    state
        .forge_stores
        .runtime_leases
        .current_holder(LEASE_ID.as_str())
        .await
        .expect("runtime lease lookup should succeed")
        .map(|holder| (holder.owner_id, holder.expires_at))
}

/// The stored owner and expiry of the lease row, released or not; the store's
/// `current_holder` hides a released row.
// TODO(AF #384): use the Forge test-support lease snapshot
async fn lease_row_owner_and_expiry(state: &AppState) -> Option<(String, chrono::DateTime<Utc>)> {
    let backend = state.writer_db().get_database_backend();
    let placeholder = match backend {
        sea_orm::DatabaseBackend::MySql => "?",
        _ => "$1",
    };
    let row = state
        .writer_db()
        .query_one_raw(sea_orm::Statement::from_sql_and_values(
            backend,
            format!(
                "SELECT owner_id, expires_at FROM aster_forge_runtime_leases WHERE lease_id = {placeholder}"
            ),
            [LEASE_ID.as_str().into()],
        ))
        .await
        .expect("runtime lease query should succeed");
    row.map(|row| {
        let owner = row
            .try_get::<String>("", "owner_id")
            .expect("owner_id should decode as a string");
        let expires_at = row
            .try_get::<chrono::DateTime<Utc>>("", "expires_at")
            .expect("expires_at should decode as a timestamp");
        (owner, expires_at)
    })
}

/// `created_at` of the lease row: it identifies the row itself, which an
/// expired takeover keeps (Forge updates the owner and expiry in place).
// TODO(AF #384): use the Forge test-support lease snapshot
async fn lease_created_at(state: &AppState) -> Option<chrono::DateTime<Utc>> {
    let backend = state.writer_db().get_database_backend();
    let placeholder = match backend {
        sea_orm::DatabaseBackend::MySql => "?",
        _ => "$1",
    };
    state
        .writer_db()
        .query_one_raw(sea_orm::Statement::from_sql_and_values(
            backend,
            format!(
                "SELECT created_at FROM aster_forge_runtime_leases WHERE lease_id = {placeholder}"
            ),
            [LEASE_ID.as_str().into()],
        ))
        .await
        .expect("runtime lease query should succeed")
        .map(|row| {
            row.try_get::<chrono::DateTime<Utc>>("", "created_at")
                .expect("created_at should decode as a timestamp")
        })
}

/// Reads the scheduled task catalog row for the cleanup task; `last_finished_at`
/// advancing is the authoritative signal that the current lease holder keeps
/// executing it. Quiet runs do not create task-history records, so the
/// catalog — not the background_task table — is the observable here. Forge's
/// scheduled task store has no read API, so the test reads the table.
// TODO(AF #384): use the Forge test-support scheduled-task reader
async fn cleanup_task_last_finished_at(state: &AppState) -> Option<chrono::DateTime<Utc>> {
    let backend = state.writer_db().get_database_backend();
    let (namespace_ph, name_ph) = match backend {
        sea_orm::DatabaseBackend::MySql => ("?", "?"),
        _ => ("$1", "$2"),
    };
    let row = state
        .writer_db()
        .query_one_raw(sea_orm::Statement::from_sql_and_values(
            backend,
            format!(
                "SELECT last_finished_at FROM aster_forge_scheduled_tasks \
                 WHERE namespace = {namespace_ph} AND task_name = {name_ph}"
            ),
            [
                NAMESPACE.as_str().into(),
                SystemRuntimeTaskKind::TaskCleanup.as_str().into(),
            ],
        ))
        .await
        .expect("scheduled task catalog query should succeed");
    row.and_then(|row| {
        row.try_get::<Option<chrono::DateTime<Utc>>>("", "last_finished_at")
            .expect("last_finished_at should decode as a timestamp")
    })
}

/// Polls an async condition until it yields a value or the timeout fires.
macro_rules! wait_for {
    ($what:expr, $poll:expr) => {
        match tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Some(value) = $poll {
                    break value;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        {
            Ok(value) => value,
            Err(_) => panic!("timed out waiting for {}", $what),
        }
    };
}

#[actix_web::test]
async fn standby_takes_over_scheduled_lease_after_holder_failure() {
    let state = setup().await;
    let state_data = web::Data::new(state.clone());

    let holder_stop = CancellationToken::new();
    let standby_stop = CancellationToken::new();
    let holder_status = TaskRuntimeStatus::default();
    let standby_status = TaskRuntimeStatus::default();

    // Start the holder first and wait for it to own the lease, so the
    // takeover observed later is really a failover, not a startup race.
    let holder = spawn_group(
        state_data.clone(),
        aster_forge_utils::id::RuntimeId::generate(),
        holder_status,
        holder_stop,
    );
    let (first_owner, _) = wait_for!("the holder to acquire the runtime lease", {
        lease_owner_and_expiry(&state).await
    });

    let held_row_created_at = lease_created_at(&state)
        .await
        .expect("the holder must own the lease row");

    let standby = spawn_group(
        state_data.clone(),
        aster_forge_utils::id::RuntimeId::generate(),
        standby_status,
        standby_stop.clone(),
    );

    // The holder crashes: its runner future is aborted, so it can neither
    // renew nor release — exactly what a kill -9 leaves behind.
    holder.abort();
    let _ = holder.await;

    let second_owner = wait_for!("the standby to take over the expired lease", {
        match lease_owner_and_expiry(&state).await {
            Some((owner, _)) if owner != first_owner => Some(owner),
            _ => None,
        }
    });
    assert_ne!(second_owner, first_owner, "a new owner must hold the lease");
    // Taking over an expired lease keeps the row (and its `created_at`).
    assert_eq!(
        lease_created_at(&state).await,
        Some(held_row_created_at),
        "an expired takeover must update the lease row in place"
    );

    // The new owner keeps renewing: the same owner still holds the lease well
    // past one TTL window after takeover, and the stored expiry stays in the
    // future — a live lease, not just a renamed row.
    tokio::time::sleep(LEASE_TTL * 2).await;
    let (renewed_owner, renewed_expires_at) = lease_owner_and_expiry(&state)
        .await
        .expect("lease row must persist after takeover");
    assert_eq!(
        renewed_owner, second_owner,
        "the standby must keep holding the lease"
    );
    assert!(
        renewed_expires_at > SystemClock.now(),
        "the taken-over lease must be renewed past now, expires at {renewed_expires_at}"
    );

    // Scheduled work keeps flowing under the new owner: the catalog's
    // last_finished_at must start advancing, proving the standby executes the
    // maintenance task it took over.
    let first_finished = wait_for!("scheduled cleanup executed after takeover", {
        cleanup_task_last_finished_at(&state).await
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    wait_for!("scheduled cleanup keeps running under the new owner", {
        let next = cleanup_task_last_finished_at(&state).await;
        next.is_some_and(|at| at > first_finished).then_some(())
    });

    // Queue consumers never touch the runtime lease: an enqueued due task is
    // claimed with real content while the scheduled group runs under the new
    // lease owner.
    let queue_task_id = insert_due_queue_task(&state).await;
    let queue_consumer = aster_yggdrasil::services::ops::task::FallbackTaskConsumer::new(
        web::Data::new(state.clone()),
    );
    let claimed = aster_forge_tasks::TaskConsumer::claim(&queue_consumer, 4)
        .await
        .expect("queue consumers must claim independently of the runtime lease");
    assert!(
        claimed.iter().any(|(task, _)| task.id == queue_task_id),
        "the due queue task must be claimable while the scheduled group runs"
    );

    standby_stop.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(10), standby).await;
}

async fn insert_due_queue_task(state: &AppState) -> i64 {
    use aster_yggdrasil_model::entities::background_task;
    use aster_yggdrasil_model::types::task::{BackgroundTaskKind, StoredTaskPayload};
    use sea_orm::{ActiveModelTrait, Set};

    let now = SystemClock.now();
    background_task::ActiveModel {
        kind: Set(BackgroundTaskKind::SystemRuntime),
        status: Set(aster_yggdrasil_model::types::task::BackgroundTaskStatus::Pending),
        creator_user_id: Set(None),
        display_name: Set("lease-overlap probe".to_string()),
        payload_json: Set(StoredTaskPayload(
            serde_json::json!({ "task_name": "task-cleanup" }).to_string(),
        )),
        result_json: Set(None),
        runtime_json: Set(None),
        steps_json: Set(None),
        progress_current: Set(0),
        progress_total: Set(1),
        status_text: Set(None),
        attempt_count: Set(0),
        max_attempts: Set(3),
        next_run_at: Set(now - chrono::Duration::seconds(30)),
        processing_token: Set(0),
        processing_started_at: Set(None),
        last_heartbeat_at: Set(None),
        lease_expires_at: Set(None),
        started_at: Set(None),
        finished_at: Set(None),
        last_error: Set(None),
        failure_can_retry: Set(None),
        expires_at: Set(now + chrono::Duration::hours(24)),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(state.writer_db())
    .await
    .expect("due queue task should insert")
    .id
}

/// Runs the leased scheduled group on one instance, counting lease
/// acquisitions (Forge configures the group once per acquisition) and probe
/// task executions, so the test sees which instance is primary.
fn spawn_probe_group(
    state: web::Data<AppState>,
    stop: CancellationToken,
    acquisitions: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    runs: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> tokio::task::JoinHandle<()> {
    let config = aster_forge_tasks::LeasedScheduledRuntimeConfig::new(
        NAMESPACE,
        LEASE_ID,
        state.runtime_id.clone(),
        state.forge_stores.runtime_leases.clone(),
        state.forge_stores.scheduled_tasks.clone(),
        state.clock.clone(),
        state.clone(),
        |panic_message| {
            RuntimeTaskRunOutcome::failed(Some("Task panicked".to_string()), panic_message)
        },
        record_scheduled_outcome,
    )
    .claim_ttl(Duration::from_secs(2))
    .lease_ttl(LEASE_TTL)
    .lease_renew_interval(RENEW_INTERVAL)
    .lease_standby_retry_interval(STANDBY_RETRY);

    tokio::spawn(async move {
        config
            .run(stop, move |runtime| {
                acquisitions.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let runs = runs.clone();
                runtime.scheduled(
                    SystemRuntimeTaskKind::TaskCleanup,
                    |_state| Duration::from_millis(100),
                    None,
                    move |_state| {
                        let runs = runs.clone();
                        async move {
                            runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            RuntimeTaskRunOutcome::quiet()
                        }
                    },
                );
            })
            .await;
    })
}

/// Two application instances (separate pools and caches over one shared
/// database) start at the same moment and race for the scheduled lease:
/// exactly one becomes primary while both run, and after the primary stops
/// the standby takes over without the old primary executing again.
#[actix_web::test]
async fn two_instances_race_for_the_lease_and_hand_over_without_dual_primary() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (first, second, _guard) = common::setup_instance_pair().await;
    let instances = [first, second];
    let acquisitions = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
    let runs = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
    let stops = [CancellationToken::new(), CancellationToken::new()];
    let mut groups = (0..2)
        .map(|index| {
            spawn_probe_group(
                web::Data::new(instances[index].clone()),
                stops[index].clone(),
                Arc::clone(&acquisitions[index]),
                Arc::clone(&runs[index]),
            )
        })
        .collect::<Vec<_>>();

    // Wait until someone is primary, then observe both instances for several
    // lease renewals: only the primary may execute scheduled work.
    wait_for!("one instance to execute scheduled work", {
        runs.iter()
            .any(|runs| runs.load(Ordering::SeqCst) > 0)
            .then_some(())
    });
    tokio::time::sleep(LEASE_TTL * 2).await;
    let counts = runs
        .iter()
        .map(|runs| runs.load(Ordering::SeqCst))
        .collect::<Vec<_>>();
    let primaries = counts.iter().filter(|count| **count > 0).count();
    assert_eq!(
        primaries, 1,
        "exactly one primary while both run: {counts:?}"
    );
    let leader = counts.iter().position(|count| *count > 0).unwrap();
    let standby = 1 - leader;
    assert_eq!(acquisitions[leader].load(Ordering::SeqCst), 1);
    assert_eq!(
        acquisitions[standby].load(Ordering::SeqCst),
        0,
        "the standby must never have acquired the lease"
    );
    let (lease_owner, _) = lease_owner_and_expiry(&instances[standby])
        .await
        .expect("the primary must hold the lease row");

    // Park the standby so the released row can be observed before anyone
    // claims it; a standby holds no lease, so its stop releases nothing.
    stops[standby].cancel();
    tokio::time::timeout(Duration::from_secs(10), &mut groups[standby])
        .await
        .expect("the standby should stop within the drain budget")
        .expect("the standby group should not panic");

    // The primary stops gracefully: it drains its group, then releases the
    // lease. Forge's release marks the row expired at the Unix epoch (keeping
    // its generation) instead of leaving it to run out.
    stops[leader].cancel();
    tokio::time::timeout(Duration::from_secs(10), &mut groups[leader])
        .await
        .expect("the primary should stop within the drain budget")
        .expect("the primary group should not panic");
    let leader_final = runs[leader].load(Ordering::SeqCst);
    assert_eq!(
        lease_row_owner_and_expiry(&instances[standby]).await,
        Some((lease_owner.clone(), chrono::DateTime::UNIX_EPOCH)),
        "a graceful stop must release the lease, not leave it to expire"
    );

    // The standby comes back and takes over the released lease.
    let standby_stop = CancellationToken::new();
    groups[standby] = spawn_probe_group(
        web::Data::new(instances[standby].clone()),
        standby_stop.clone(),
        Arc::clone(&acquisitions[standby]),
        Arc::clone(&runs[standby]),
    );

    wait_for!("the standby to take over scheduled work", {
        (runs[standby].load(Ordering::SeqCst) > 0).then_some(())
    });
    let (new_owner, _) = lease_owner_and_expiry(&instances[leader])
        .await
        .expect("the standby must hold the lease row");
    assert_ne!(new_owner, lease_owner, "the lease must change hands");
    assert_eq!(acquisitions[standby].load(Ordering::SeqCst), 1);
    assert_eq!(acquisitions[leader].load(Ordering::SeqCst), 1);
    let standby_before = runs[standby].load(Ordering::SeqCst);
    wait_for!("the new primary to keep executing", {
        (runs[standby].load(Ordering::SeqCst) > standby_before).then_some(())
    });
    assert_eq!(
        runs[leader].load(Ordering::SeqCst),
        leader_final,
        "the stopped primary must not execute after handing over"
    );

    standby_stop.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(10), &mut groups[standby]).await;
}
