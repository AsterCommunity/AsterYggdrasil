use aster_forge_audit::{AuditLogCreate, AuditWriter};
use aster_forge_utils::idempotency_key::IdempotencyKey;
use chrono::{DateTime, Utc};

use super::context::AuditContext;
use crate::config::RuntimeConfig;
use crate::runtime::{RuntimeConfigRuntimeState, SharedRuntimeState};
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

/// Checks the runtime configuration's audit recording allowlist for one
/// action; unlisted actions are dropped before any write work happens.
pub fn should_record<S: RuntimeConfigRuntimeState>(state: &S, action: AuditAction) -> bool {
    state.runtime_config().should_record_audit_action(action)
}

/// [`should_record`] variant taking the runtime configuration explicitly, for
/// call sites that hold a config reference instead of full runtime state.
pub fn should_record_with_config(runtime_config: &RuntimeConfig, action: AuditAction) -> bool {
    runtime_config.should_record_audit_action(action)
}

/// Audit record skeleton for the lazy-details entry points; details JSON is
/// built only after the allowlist check passes.
#[derive(Clone, Copy)]
pub struct AuditLogInput<'a> {
    /// Actor identity and request metadata.
    pub ctx: &'a AuditContext,
    /// Audited action kind.
    pub action: AuditAction,
    /// Entity class the action targeted.
    pub entity_type: AuditEntityType,
    /// ID of the targeted entity row, when the action addresses one.
    pub entity_id: Option<i64>,
    /// Human-readable entity name captured at write time.
    pub entity_name: Option<&'a str>,
}

/// One audited event: its idempotency key is minted once, with the event, so a replay of the
/// writer's recovery queue stores it once.
fn audit_log_request(
    ctx: &AuditContext,
    action: AuditAction,
    entity_type: AuditEntityType,
    entity_id: Option<i64>,
    entity_name: Option<&str>,
    details: Option<serde_json::Value>,
    created_at: DateTime<Utc>,
) -> Option<AuditLogCreate> {
    let idempotency_key =
        match IdempotencyKey::parse(&format!("audit:{}", uuid::Uuid::new_v4().as_hyphenated())) {
            Ok(key) => key,
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    action = action.as_str(),
                    "audit idempotency key was refused; dropping the audit record"
                );
                return None;
            }
        };
    Some(AuditLogCreate {
        idempotency_key,
        user_id: ctx.user_id,
        action: action.as_str().to_string(),
        entity_type: entity_type.as_str().to_string(),
        entity_id,
        entity_name: entity_name.map(ToOwned::to_owned),
        details: details.map(|value| value.to_string()),
        ip_address: ctx.ip_address.clone(),
        user_agent: ctx.user_agent.clone(),
        created_at,
    })
}

async fn record_prechecked(
    writer: &AuditWriter,
    created_at: DateTime<Utc>,
    input: AuditLogInput<'_>,
    details: Option<serde_json::Value>,
) {
    let Some(request) = audit_log_request(
        input.ctx,
        input.action,
        input.entity_type,
        input.entity_id,
        input.entity_name,
        details,
        created_at,
    ) else {
        return;
    };

    // Admission is best-effort: overflow records fall back to direct writes inside
    // the writer, and the shutdown drain reconciles whatever remains queued.
    if let Err(error) = writer.record(request).await {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            action = input.action.as_str(),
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
    S: SharedRuntimeState,
{
    if !should_record(state, action) {
        return;
    }

    record_prechecked(
        state.audit_writer(),
        state.clock().now(),
        AuditLogInput {
            ctx,
            action,
            entity_type,
            entity_id,
            entity_name,
        },
        details,
    )
    .await;
}

/// Records one audit entry through an explicit writer and runtime config, for components
/// that hold those instead of the full runtime state (the mail outbox dispatcher). Details
/// JSON is built lazily only after the allowlist check passes.
pub async fn log_with_writer_and_config<F>(
    writer: &AuditWriter,
    runtime_config: &RuntimeConfig,
    created_at: DateTime<Utc>,
    input: AuditLogInput<'_>,
    details: F,
) where
    F: FnOnce() -> Option<serde_json::Value>,
{
    if !should_record_with_config(runtime_config, input.action) {
        return;
    }

    record_prechecked(writer, created_at, input, details()).await;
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
    S: SharedRuntimeState,
    F: FnOnce() -> Option<serde_json::Value>,
{
    if !should_record(state, action) {
        return;
    }

    record_prechecked(
        state.audit_writer(),
        state.clock().now(),
        AuditLogInput {
            ctx,
            action,
            entity_type,
            entity_id,
            entity_name,
        },
        details(),
    )
    .await;
}
