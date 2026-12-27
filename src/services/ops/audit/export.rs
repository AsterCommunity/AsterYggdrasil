//! CSV export of the audit log: Forge's streaming export (keyset pages, formula-safe cells), with
//! the actor's username and the details payload as Yggdrasil's own columns.

use std::collections::{HashMap, HashSet};

use aster_forge_audit::{
    AuditCsvExport, AuditCsvExportError, AuditCsvLayout, AuditCsvProductColumns, AuditLogColumn,
    AuditLogEntry, AuditLogOrder,
};
use aster_forge_auth::accounts::AccountStore;
use aster_forge_utils::csv::{ByteOrderMark, CsvCell};
use futures::Stream;
use sea_orm::DatabaseConnection;

use super::filters::AuditLogFilters;
use super::query::flush_audit_writer;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::user::account::AccountUser;

#[cfg(test)]
mod tests;

/// The name the export is downloaded as.
pub const AUDIT_CSV_FILE_NAME: &str = "asteryggdrasil-audit.csv";

/// Yggdrasil's own columns of the export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditCsvColumn {
    /// The actor's current username; empty for system events and deleted accounts.
    ActorUsername,
    /// The details payload as stored: the JSON the admin listing shows.
    Details,
}

/// Loads the usernames of each page's actors, one lookup per page.
pub struct AuditCsvActors {
    db: DatabaseConnection,
    accounts: AccountStore,
}

impl AuditCsvProductColumns for AuditCsvActors {
    type Column = AuditCsvColumn;
    type Batch = HashMap<i64, String>;
    /// The actor's current username.
    type Row = String;
    type Error = AsterError;

    async fn load_batch(&self, entries: &[AuditLogEntry]) -> Result<Self::Batch> {
        let ids: Vec<i64> = entries
            .iter()
            .map(|entry| entry.user_id)
            .filter(|user_id| *user_id > 0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        Ok(AccountUser::find_many(&self.db, &self.accounts, &ids)
            .await?
            .into_iter()
            .map(|(id, user)| (id, user.username().to_owned()))
            .collect())
    }

    fn lookup<'a>(&self, batch: &'a Self::Batch, entry: &AuditLogEntry) -> Option<&'a Self::Row> {
        batch.get(&entry.user_id)
    }

    fn cell<'a>(
        &'a self,
        column: AuditCsvColumn,
        entry: &'a AuditLogEntry,
        row: Option<&'a Self::Row>,
    ) -> CsvCell<'a> {
        match column {
            AuditCsvColumn::ActorUsername => CsvCell::from(row.map(String::as_str)),
            AuditCsvColumn::Details => CsvCell::from(entry.details.as_deref()),
        }
    }
}

/// The export's columns, in order, each headed by its name.
fn layout() -> AuditCsvLayout<AuditCsvColumn> {
    AuditCsvLayout::new(ByteOrderMark::Omit)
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
        .forge("truncated", AuditLogColumn::Truncated)
}

/// Starts the export of every entry matching `filters`, newest first, as the admin listing
/// orders them. The buffered writer is flushed first, so the export includes the records
/// admitted just before it.
///
/// # Errors
///
/// The store's error when the export's snapshot read fails.
pub async fn export_csv<S: SharedRuntimeState>(
    state: &S,
    filters: &AuditLogFilters,
) -> Result<AuditCsvExport<AuditCsvActors>> {
    flush_audit_writer(state.audit_writer()).await;
    let actors = AuditCsvActors {
        db: state.reader_db().clone(),
        accounts: state.accounts().accounts().clone(),
    };
    state
        .audit_store()
        .export_csv(
            filters.store_filter(),
            AuditLogOrder::default(),
            layout(),
            actors,
        )
        .await
        .map_err(export_error)
}

/// The export's chunks: the header, then one chunk per page. The response is already under
/// way when a page fails, so the client sees only a file cut short: the failure is logged here.
pub fn csv_chunks(
    export: AuditCsvExport<AuditCsvActors>,
) -> impl Stream<Item = Result<Vec<u8>>> + 'static {
    futures::stream::try_unfold(export, |mut export| async move {
        let chunk = export.next_chunk().await.map_err(|error| {
            let error = export_error(error);
            tracing::error!(
                %error,
                total = export.total(),
                rows_written = export.rows_written(),
                "audit CSV export failed after the response started"
            );
            error
        })?;
        Ok(chunk.map(|chunk| (chunk, export)))
    })
}

fn export_error(error: AuditCsvExportError<AsterError>) -> AsterError {
    match error {
        AuditCsvExportError::NoColumns => {
            AsterError::internal_error("the audit CSV layout has no columns")
        }
        AuditCsvExportError::Store(error) => error.into(),
        AuditCsvExportError::Product(error) => error,
    }
}
