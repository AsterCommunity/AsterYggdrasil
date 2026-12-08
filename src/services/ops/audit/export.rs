//! Streaming CSV export of the audit log for operators.
//!
//! Forge's [`aster_forge_audit::AuditLogStore::export_csv`] owns the rows (the
//! listing's filters, newest first, bounded by a snapshot and read in keyset
//! pages of [`aster_forge_audit::AUDIT_CSV_BATCH_SIZE`]), the cell encoding
//! (RFC 4180 quoting and formula neutralization) and the chunking. The product
//! owns the row limit, the file name, the column set and labels, and the two
//! product columns: the actor's username, loaded once per page, and the
//! details payload. Details are exported as stored, the same text the listing
//! returns to the same operators; secrets are redacted when the entry is
//! written (`services::ops::config::system` stores redacted config values).

use std::collections::{HashMap, HashSet};
use std::future::Future;

use actix_web::web::Bytes;
use aster_forge_audit::{
    AuditCsvExport, AuditCsvExportError, AuditCsvLayout, AuditCsvProductColumns, AuditLogColumn,
    AuditLogEntry, AuditLogOrder,
};
use aster_forge_utils::csv::{ByteOrderMark, CsvCell};
use futures::Stream;
use sea_orm::DatabaseConnection;

use super::filters::AuditLogFilters;
use super::query::flush_audit_writer;
use crate::db::repository::user_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;

/// Largest number of rows one export may contain. An export that matches more
/// is refused before any byte is sent; narrow the filters instead.
pub const AUDIT_CSV_EXPORT_MAX_ROWS: u64 = 100_000;

/// The product's columns of an audit export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditCsvColumn {
    /// The acting user's username; empty for system events and deleted users.
    ActorUsername,
    /// The stored details payload (JSON text); empty when the entry has none.
    Details,
}

/// Loads the usernames of every actor on a page with one query.
pub struct AuditCsvActors {
    db: DatabaseConnection,
}

impl AuditCsvProductColumns for AuditCsvActors {
    type Column = AuditCsvColumn;
    type Batch = HashMap<i64, String>;
    type Error = AsterError;

    fn load_batch(
        &self,
        entries: &[AuditLogEntry],
    ) -> impl Future<Output = Result<Self::Batch>> + Send {
        let user_ids = entries
            .iter()
            .map(|entry| entry.user_id)
            .filter(|user_id| *user_id > 0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        async move {
            Ok(user_repo::find_by_ids(&self.db, &user_ids)
                .await?
                .into_iter()
                .map(|user| (user.id, user.username))
                .collect())
        }
    }

    fn cell<'a>(
        &'a self,
        column: AuditCsvColumn,
        entry: &'a AuditLogEntry,
        batch: &'a HashMap<i64, String>,
    ) -> CsvCell<'a> {
        match column {
            AuditCsvColumn::ActorUsername => {
                CsvCell::from(batch.get(&entry.user_id).map(String::as_str))
            }
            AuditCsvColumn::Details => CsvCell::from(entry.details.as_deref()),
        }
    }
}

/// The columns of the file, in order. The UTF-8 byte order mark lets
/// spreadsheet applications read non-ASCII names correctly.
fn layout() -> AuditCsvLayout<AuditCsvColumn> {
    AuditCsvLayout::new(ByteOrderMark::Utf8)
        .forge("id", AuditLogColumn::Id)
        .forge("created_at", AuditLogColumn::CreatedAt)
        .forge("actor_user_id", AuditLogColumn::UserId)
        .product("actor_username", AuditCsvColumn::ActorUsername)
        .forge("action", AuditLogColumn::Action)
        .forge("entity_type", AuditLogColumn::EntityType)
        .forge("entity_id", AuditLogColumn::EntityId)
        .forge("entity_name", AuditLogColumn::EntityName)
        .product("details", AuditCsvColumn::Details)
        .forge("ip_address", AuditLogColumn::IpAddress)
        .forge("user_agent", AuditLogColumn::UserAgent)
}

/// A prepared export: its snapshot row count, file name and body.
pub struct AuditCsvDownload {
    export: AuditCsvExport<AuditCsvActors>,
    file_name: String,
}

impl AuditCsvDownload {
    /// Matching rows at the export's snapshot.
    pub const fn total(&self) -> u64 {
        self.export.total()
    }

    /// The attachment file name, from the export time in UTC.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The file as a stream of chunks: the header, then one chunk per page.
    /// Only one page is held at a time; dropping the stream (a client that
    /// disconnects) stops the export.
    pub fn into_stream(self) -> impl Stream<Item = Result<Bytes>> + 'static {
        futures::stream::try_unfold(self.export, |mut export| async move {
            Ok(export
                .next_chunk()
                .await
                .map_err(export_error)?
                .map(|chunk| (Bytes::from(chunk), export)))
        })
    }
}

/// Prepares a CSV export of the entries matching `filters`, newest first.
///
/// Flushes the buffered audit writer first, then reads the export snapshot.
/// The flush is best effort, as for the admin listing: when it fails it is
/// logged and the export proceeds, so records still queued in the writer may be
/// missing from the file.
///
/// # Errors
///
/// A validation error when more than [`AUDIT_CSV_EXPORT_MAX_ROWS`] rows match,
/// and a database error when the snapshot cannot be read.
pub async fn prepare_csv_export<S: SharedRuntimeState>(
    state: &S,
    filters: &AuditLogFilters,
) -> Result<AuditCsvDownload> {
    flush_audit_writer(state.audit_writer()).await;
    let export = state
        .forge_stores()
        .audit_logs
        .export_csv(
            filters.forge_filter(),
            AuditLogOrder::default(),
            layout(),
            AuditCsvActors {
                db: state.reader_db().clone(),
            },
        )
        .await
        .map_err(export_error)?;
    ensure_export_size(export.total())?;
    let file_name = format!(
        "asteryggdrasil-audit-{}.csv",
        crate::runtime::clock::read_time(state.clock())?.format("%Y%m%dT%H%M%SZ")
    );
    Ok(AuditCsvDownload { export, file_name })
}

fn ensure_export_size(total: u64) -> Result<()> {
    if total > AUDIT_CSV_EXPORT_MAX_ROWS {
        return Err(AsterError::validation_error(format!(
            "the audit export matches {total} rows, more than the {AUDIT_CSV_EXPORT_MAX_ROWS} \
             one export may contain; narrow the filters"
        )));
    }
    Ok(())
}

fn export_error(error: AuditCsvExportError<AsterError>) -> AsterError {
    match error {
        AuditCsvExportError::Store(error) => AsterError::from(error),
        AuditCsvExportError::Product(error) => error,
        AuditCsvExportError::NoColumns => {
            AsterError::internal_error("the audit CSV layout has no columns")
        }
    }
}

#[cfg(test)]
mod tests;
