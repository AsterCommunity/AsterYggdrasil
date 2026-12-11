use super::context::AuditContext;
use crate::runtime::{AuditRuntimeState, RuntimeConfigRuntimeState};
use aster_forge_audit::AuditLogCreate;
use aster_forge_utils::idempotency_key::{IdempotencyKey, IdempotencyKeyError};
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

/// Checks the runtime configuration's audit recording allowlist for one
/// action; unlisted actions are dropped before any write work happens.
pub fn should_record<S: RuntimeConfigRuntimeState>(state: &S, action: AuditAction) -> bool {
    state.runtime_config().audit_log().should_record(action)
}

pub(super) fn audit_log_request(
    ctx: &AuditContext,
    action: AuditAction,
    entity_type: AuditEntityType,
    entity_id: Option<i64>,
    entity_name: Option<&str>,
    details: Option<serde_json::Value>,
) -> Result<AuditLogCreate, IdempotencyKeyError> {
    Ok(AuditLogCreate {
        // One key per audited event: the writer retries a batch under the same key.
        idempotency_key: IdempotencyKey::parse(&uuid::Uuid::new_v4().to_string())?,
        user_id: ctx.user_id,
        action: action.as_str().to_string(),
        entity_type: entity_type.as_str().to_string(),
        entity_id,
        entity_name: entity_name.map(ToOwned::to_owned),
        details: details.map(|value| value.to_string()),
        ip_address: ctx.ip_address.clone(),
        user_agent: ctx.user_agent.clone(),
    })
}

async fn record_prechecked<S: AuditRuntimeState>(
    state: &S,
    ctx: &AuditContext,
    action: AuditAction,
    entity_type: AuditEntityType,
    entity_id: Option<i64>,
    entity_name: Option<&str>,
    details: Option<serde_json::Value>,
) {
    let request = match audit_log_request(ctx, action, entity_type, entity_id, entity_name, details)
    {
        Ok(request) => request,
        Err(error) => {
            tracing::warn!(?error, action = action.as_str(), "audit record key refused");
            return;
        }
    };

    // Admission is best-effort: overflow records fall back to direct writes inside
    // the writer, and the shutdown drain reconciles whatever remains queued.
    if let Err(error) = state.audit_writer().record(request).await {
        tracing::warn!(
            ?error,
            action = action.as_str(),
            "audit record admission failed"
        );
    }
}

/// Records one audit entry through the buffered writer after the allowlist
/// check; details JSON is passed pre-built.
pub async fn log<S>(
    state: &S,
    ctx: &AuditContext,
    action: AuditAction,
    entity_type: AuditEntityType,
    entity_id: Option<i64>,
    entity_name: Option<&str>,
    details: Option<serde_json::Value>,
) where
    S: AuditRuntimeState + RuntimeConfigRuntimeState,
{
    if !should_record(state, action) {
        return;
    }

    record_prechecked(
        state,
        ctx,
        action,
        entity_type,
        entity_id,
        entity_name,
        details,
    )
    .await;
}

/// [`log`] variant building the details JSON lazily, so serialization cost is
/// only paid for actions the allowlist admits.
pub async fn log_with_details<S, F>(
    state: &S,
    ctx: &AuditContext,
    action: AuditAction,
    entity_type: AuditEntityType,
    entity_id: Option<i64>,
    entity_name: Option<&str>,
    details: F,
) where
    S: AuditRuntimeState + RuntimeConfigRuntimeState,
    F: FnOnce() -> Option<serde_json::Value>,
{
    if !should_record(state, action) {
        return;
    }

    record_prechecked(
        state,
        ctx,
        action,
        entity_type,
        entity_id,
        entity_name,
        details(),
    )
    .await;
}
