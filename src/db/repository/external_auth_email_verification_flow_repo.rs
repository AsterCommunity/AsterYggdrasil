//! Repository helpers for external auth email verification flows.

use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QuerySelect, sea_query::Expr,
};

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::lock::LockingSelect;
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::external_auth_email_verification_flow::{
    self, Entity as ExternalAuthEmailVerificationFlow,
};

/// Inserts a new external auth email verification flow row.
pub async fn create(
    db: &DatabaseConnection,
    model: external_auth_email_verification_flow::ActiveModel,
) -> Result<external_auth_email_verification_flow::Model> {
    model.insert(db).await.map_err(AsterError::from)
}

/// Finds a still-active flow by its flow token hash.
///
/// "Active" means unconsumed and unexpired at `now`; returns `None` otherwise.
pub async fn find_active_by_flow_token_hash(
    db: &DatabaseConnection,
    flow_token_hash: &str,
    now: chrono::DateTime<Utc>,
) -> Result<Option<external_auth_email_verification_flow::Model>> {
    ExternalAuthEmailVerificationFlow::find()
        .filter(external_auth_email_verification_flow::Column::FlowTokenHash.eq(flow_token_hash))
        .filter(external_auth_email_verification_flow::Column::ConsumedAt.is_null())
        .filter(external_auth_email_verification_flow::Column::ExpiresAt.gt(now))
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Finds a still-active flow by the hash of the emailed verification token.
///
/// "Active" means unconsumed and unexpired at `now`; returns `None` otherwise.
pub async fn find_active_by_verification_token_hash(
    db: &DatabaseConnection,
    verification_token_hash: &str,
    now: chrono::DateTime<Utc>,
) -> Result<Option<external_auth_email_verification_flow::Model>> {
    ExternalAuthEmailVerificationFlow::find()
        .filter(
            external_auth_email_verification_flow::Column::VerificationTokenHash
                .eq(verification_token_hash),
        )
        .filter(external_auth_email_verification_flow::Column::ConsumedAt.is_null())
        .filter(external_auth_email_verification_flow::Column::ExpiresAt.gt(now))
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Locks the flow row for the rest of the caller's transaction (`SELECT ... FOR UPDATE` on
/// PostgreSQL/MySQL; SQLite write transactions already hold the writer lock), so a concurrent
/// completion of the same flow waits here and then sees it consumed. Returns `None` when the
/// flow is gone; the caller checks consumption and expiry on the locked row.
pub async fn lock_by_id<C: InTransaction>(
    db: &C,
    id: i64,
) -> Result<Option<aster_forge_db::lock::Locked<'_, external_auth_email_verification_flow::Model>>>
{
    ExternalAuthEmailVerificationFlow::find()
        .filter(external_auth_email_verification_flow::Column::Id.eq(id))
        .one_for_update(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(aster_forge_db::lock::LockedOne::into_option)
}

/// Replaces the flow token of a still-active flow, guarded on the current token hash.
///
/// Returns `false` when the flow was consumed, expired or already given another token, so
/// two concurrent replacements leave exactly one valid token.
pub async fn replace_flow_token<C: ConnectionTrait>(
    db: &C,
    id: i64,
    current_flow_token_hash: &str,
    next_flow_token_hash: &str,
    now: chrono::DateTime<Utc>,
) -> Result<bool> {
    let result = ExternalAuthEmailVerificationFlow::update_many()
        .col_expr(
            external_auth_email_verification_flow::Column::FlowTokenHash,
            Expr::value(next_flow_token_hash.to_string()),
        )
        .filter(external_auth_email_verification_flow::Column::Id.eq(id))
        .filter(
            external_auth_email_verification_flow::Column::FlowTokenHash
                .eq(current_flow_token_hash),
        )
        .filter(external_auth_email_verification_flow::Column::ConsumedAt.is_null())
        .filter(external_auth_email_verification_flow::Column::ExpiresAt.gt(now))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Whether any flow requested a verification mail to `target_email` at or after `since`.
pub async fn mail_requested_for_target_since<C: ConnectionTrait>(
    db: &C,
    target_email: &str,
    since: chrono::DateTime<Utc>,
) -> Result<bool> {
    ExternalAuthEmailVerificationFlow::find()
        .select_only()
        .column(external_auth_email_verification_flow::Column::Id)
        .filter(external_auth_email_verification_flow::Column::TargetEmail.eq(target_email))
        .filter(external_auth_email_verification_flow::Column::EmailRequestedAt.gte(since))
        .into_tuple::<i64>()
        .one(db)
        .await
        .map(|found| found.is_some())
        .map_err(AsterError::from)
}

/// Whether any flow of the same external identity requested a verification mail at or after
/// `since`, whatever address it targeted.
pub async fn mail_requested_for_identity_since<C: ConnectionTrait>(
    db: &C,
    flow: &external_auth_email_verification_flow::Model,
    since: chrono::DateTime<Utc>,
) -> Result<bool> {
    ExternalAuthEmailVerificationFlow::find()
        .select_only()
        .column(external_auth_email_verification_flow::Column::Id)
        .filter(external_auth_email_verification_flow::Column::ProviderId.eq(flow.provider_id))
        .filter(external_auth_email_verification_flow::Column::Subject.eq(flow.subject.as_str()))
        .filter(
            external_auth_email_verification_flow::Column::IdentityNamespace
                .eq(flow.identity_namespace.as_str()),
        )
        .filter(external_auth_email_verification_flow::Column::EmailRequestedAt.gte(since))
        .into_tuple::<i64>()
        .one(db)
        .await
        .map(|found| found.is_some())
        .map_err(AsterError::from)
}

/// Records an email verification request on a flow: target email, token hash, and request time.
///
/// The guarded update only applies to flows that have no verification token yet (one email
/// request per flow), are unconsumed, and are unexpired at `now`. Returns `false` when those
/// conditions are not met; nothing is modified in that case.
pub async fn update_email_request<C: ConnectionTrait>(
    db: &C,
    flow: external_auth_email_verification_flow::Model,
    target_email: &str,
    verification_token_hash: &str,
    now: chrono::DateTime<Utc>,
) -> Result<bool> {
    let result = ExternalAuthEmailVerificationFlow::update_many()
        .col_expr(
            external_auth_email_verification_flow::Column::TargetEmail,
            Expr::value(Some(target_email.to_string())),
        )
        .col_expr(
            external_auth_email_verification_flow::Column::VerificationTokenHash,
            Expr::value(Some(verification_token_hash.to_string())),
        )
        .col_expr(
            external_auth_email_verification_flow::Column::EmailRequestedAt,
            Expr::value(Some(now)),
        )
        .filter(external_auth_email_verification_flow::Column::Id.eq(flow.id))
        .filter(external_auth_email_verification_flow::Column::VerificationTokenHash.is_null())
        .filter(external_auth_email_verification_flow::Column::ConsumedAt.is_null())
        .filter(external_auth_email_verification_flow::Column::ExpiresAt.gt(now))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Marks a flow as consumed with a guarded single-use update.
///
/// Returns `true` only when the flow was still unconsumed and unexpired at `now`; returns
/// `false` when it was already consumed or expired, so concurrent callbacks yield exactly one
/// winner.
pub async fn mark_consumed_if_unused<C: ConnectionTrait>(
    db: &C,
    id: i64,
    now: chrono::DateTime<Utc>,
) -> Result<bool> {
    let result = ExternalAuthEmailVerificationFlow::update_many()
        .col_expr(
            external_auth_email_verification_flow::Column::ConsumedAt,
            Expr::value(Some(now)),
        )
        .filter(external_auth_email_verification_flow::Column::Id.eq(id))
        .filter(external_auth_email_verification_flow::Column::ConsumedAt.is_null())
        .filter(external_auth_email_verification_flow::Column::ExpiresAt.gt(now))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Deletes email verification flows whose `expires_at` is before `now`, returning the number
/// of rows removed.
pub async fn cleanup_expired(db: &DatabaseConnection, now: chrono::DateTime<Utc>) -> Result<u64> {
    let result = ExternalAuthEmailVerificationFlow::delete_many()
        .filter(external_auth_email_verification_flow::Column::ExpiresAt.lt(now))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected)
}
