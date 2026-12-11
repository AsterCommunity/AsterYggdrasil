//! `account_purge` background task: step 2 of an account deletion. The deletion (step 1, in
//! the administrator's request) queues it in the same transaction; the worker removes the
//! deleted account's Minecraft profiles, textures and profile row.

use super::super::types::{
    AccountPurgeTaskPayload, AccountPurgeTaskResult, TaskPayload, TaskResult,
};
use super::TaskProcessFuture;
use crate::config::RuntimeConfig;
use crate::errors::AsterError;
use crate::runtime::AppState;
use crate::services::ops::task::dispatch::TaskLane;
use aster_forge_tasks::TaskExecutionContext;
use aster_yggdrasil_model::entities::background_task;
use aster_yggdrasil_model::types::task::BackgroundTaskKind;

const NO_STEPS: &[aster_forge_tasks::TaskStepSpec] = &[];
/// A purge that keeps failing on a transient error gets several chances; it is idempotent (a
/// purged account is no longer a deleted one to purge, and the next run answers `purged: false`).
const MAX_ATTEMPTS: i32 = 5;

pub(crate) struct AccountPurgeTask;

impl
    aster_forge_tasks::BackgroundTaskSpec<
        AppState,
        background_task::Model,
        RuntimeConfig,
        TaskExecutionContext,
        AsterError,
    > for AccountPurgeTask
{
    type Kind = BackgroundTaskKind;
    type Lane = TaskLane;
    type Payload = AccountPurgeTaskPayload;
    type Result = AccountPurgeTaskResult;
    type PayloadEnvelope = TaskPayload;
    type ResultEnvelope = TaskResult;

    const KIND: BackgroundTaskKind = BackgroundTaskKind::AccountPurge;

    fn step_specs() -> &'static [aster_forge_tasks::TaskStepSpec] {
        NO_STEPS
    }

    fn lane() -> TaskLane {
        TaskLane::Fallback
    }

    fn max_attempts(_runtime_config: &RuntimeConfig) -> i32 {
        MAX_ATTEMPTS
    }

    fn wrap_payload(payload: Self::Payload) -> TaskPayload {
        TaskPayload::AccountPurge(payload)
    }

    fn wrap_result(result: Self::Result) -> TaskResult {
        TaskResult::AccountPurge(result)
    }

    fn process<'a>(
        state: &'a AppState,
        task: &'a background_task::Model,
        context: TaskExecutionContext,
    ) -> TaskProcessFuture<'a> {
        Box::pin(async move {
            let payload = super::decode_payload_as::<Self>(task)?;
            let purged =
                crate::services::user::admin::purge_deleted_user(state, payload.account_id).await?;
            let result = match purged {
                Some(purged) => AccountPurgeTaskResult {
                    purged: true,
                    profiles: purged.profiles,
                    profile_textures: purged.profile_textures,
                    wardrobe_textures: purged.wardrobe_textures,
                },
                None => AccountPurgeTaskResult {
                    purged: false,
                    profiles: 0,
                    profile_textures: 0,
                    wardrobe_textures: 0,
                },
            };
            let result_json = aster_yggdrasil_model::types::task::StoredTaskResult(
                super::serialize_result::<Self>(&result)?.into(),
            );
            super::super::mark_task_succeeded(
                state,
                context.lease_guard(),
                Some(&result_json),
                1,
                1,
                None,
                &[],
            )
            .await?;
            Ok(())
        })
    }

    fn retry_class(error: &AsterError) -> aster_forge_tasks::TaskRetryClass {
        match error {
            // The purge is one transaction plus object releases after the commit: a database
            // or storage outage resolves on a later attempt.
            AsterError::DatabaseConnection(_)
            | AsterError::DatabaseOperation(_)
            | AsterError::DatabaseOperationClassified { .. }
            | AsterError::TaskInterrupted { .. }
            | AsterError::InternalError(_) => aster_forge_tasks::TaskRetryClass::Auto,
            _ => aster_forge_tasks::TaskRetryClass::Never,
        }
    }
}

#[cfg(test)]
mod tests;
