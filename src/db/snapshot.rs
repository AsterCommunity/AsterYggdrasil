//! Read-only snapshot transactions for multi-statement reads.

use crate::errors::{AsterError, Result};
use sea_orm::{
    AccessMode, DatabaseBackend, DatabaseConnection, DatabaseTransaction, IsolationLevel,
    TransactionTrait,
};

/// Begins a read-only transaction in which every statement observes the same
/// committed snapshot.
///
/// Use it when a response is assembled from several queries that must agree
/// with each other (a selection and its projection). PostgreSQL and MySQL run
/// it as `REPEATABLE READ READ ONLY`; SQLite needs no option because a WAL read
/// transaction already keeps the snapshot of its first read until it ends.
///
/// # Errors
///
/// Returns an error when the transaction cannot be started.
pub async fn begin_read_snapshot(db: &DatabaseConnection) -> Result<DatabaseTransaction> {
    let (isolation, access) = match db.get_database_backend() {
        DatabaseBackend::Postgres | DatabaseBackend::MySql => (
            Some(IsolationLevel::RepeatableRead),
            Some(AccessMode::ReadOnly),
        ),
        _ => (None, None),
    };
    db.begin_with_config(isolation, access)
        .await
        .map_err(AsterError::from)
}
