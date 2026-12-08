use crate::config::operations;
use crate::db::repository::background_task_repo;
use crate::errors::Result;
use crate::runtime::DatabaseRuntimeState;
use aster_forge_db::transaction;
use aster_forge_tasks::TaskLease;
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::task::BackgroundTaskKind;

use super::TASK_LEASE_TTL;
use super::lane::{TaskLane, TaskLaneConfig, task_lane};

struct BackgroundTaskClaimStore<'a, State> {
    state: &'a State,
}

#[async_trait::async_trait]
impl<State> aster_forge_tasks::TaskClaimStore<background_task::Model, BackgroundTaskKind, TaskLane>
    for BackgroundTaskClaimStore<'_, State>
where
    State: DatabaseRuntimeState + Sync,
{
    type Error = crate::errors::AsterError;

    /// Atomically claims up to `request.max_claim` due tasks for the lane.
    ///
    /// Selection, the shared concurrency quota recheck, and the per-row
    /// processing-token CAS all run inside one transaction: the shared quota
    /// row is locked first, the clock is read again under the lock, the
    /// currently active task count is rechecked against `lane_config.limit`,
    /// and only then are due rows claimed with fenced token updates.
    async fn claim(
        &self,
        request: aster_forge_tasks::TaskClaimRequest<BackgroundTaskKind, TaskLane>,
    ) -> Result<Vec<(background_task::Model, TaskLease)>> {
        let lane_config = request.lane;
        let claim_limit = aster_forge_tasks::claim_limit_to_u64(request.max_claim);

        transaction::with_transaction(self.state.writer_db(), async |txn| {
            aster_forge_db::pause_point!("background_task_claim.before_quota_lock");
            let quota = self
                .state
                .forge_stores()
                .system_config
                .lock_key_in(txn, operations::BACKGROUND_TASK_MAX_CONCURRENCY_KEY)
                .await?;
            // Read after the quota lock, which may have waited behind another claim: the claim
            // times derive from this reading, never from one taken before the lock (#169).
            let now = self.state.clock().now(&quota)?;
            let stale_before = request.lease_ttl.stale_before(now);
            let lease_expires_at = request.lease_ttl.expires_at(now);
            let active = background_task_repo::count_active_processing_by_kinds(
                txn,
                now,
                lane_config.kinds,
            )
            .await?;
            let available = aster_forge_tasks::available_lane_capacity(lane_config.limit, active);
            if available == 0 {
                tracing::debug!(
                    lane = ?lane_config.lane,
                    active,
                    limit = lane_config.limit,
                    "background task lane reached capacity before batch claim"
                );
                return Ok(Vec::new());
            }

            let due = background_task_repo::list_claimable_by_kinds(
                txn,
                now,
                stale_before,
                lane_config.kinds,
                claim_limit,
            )
            .await?;
            let candidates = aster_forge_tasks::task_claim_candidates(&due)?;

            let mut claimed = Vec::with_capacity(candidates.len());
            for candidate in candidates {
                if claimed.len() >= available {
                    break;
                }

                let did_claim = background_task_repo::try_claim(
                    txn,
                    candidate.task_id,
                    candidate.expected_processing_token,
                    now,
                    stale_before,
                    candidate.next_processing_token,
                    lease_expires_at,
                )
                .await?;
                if !did_claim {
                    continue;
                }

                if let Some(row) = due.iter().find(|row| row.id == candidate.task_id) {
                    claimed.push((
                        row.clone(),
                        TaskLease::new(candidate.task_id, candidate.next_processing_token),
                    ));
                }
            }

            Ok(claimed)
        })
        .await
    }
}

pub(super) async fn claim_due_for_lane(
    state: &(impl DatabaseRuntimeState + Sync),
    lane_config: TaskLaneConfig,
    max_claim: usize,
) -> Result<Vec<(background_task::Model, TaskLease)>> {
    aster_forge_tasks::claim_due_for_lane(
        &BackgroundTaskClaimStore { state },
        lane_config,
        max_claim,
        TASK_LEASE_TTL,
        task_lane,
    )
    .await
}
