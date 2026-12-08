use futures::StreamExt;

use super::*;
use crate::runtime::AppState;
use crate::runtime::test_support::{memory_database_with_clock, setup_state_from_db, wall_now};
use aster_forge_audit::{AUDIT_CSV_BATCH_SIZE, AuditLogCreate};
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

fn unfiltered() -> AuditLogFilters {
    AuditLogFilters {
        user_id: None,
        action: None,
        entity_type: None,
        entity_id: None,
        after: None,
        before: None,
    }
}

/// Stores `count` entries in one transaction, `entity_id` counting from 1.
async fn insert_entries(state: &AppState, count: i64, action: AuditAction) {
    let store = &state.forge_stores.audit_logs;
    aster_forge_db::transaction::with_transaction(state.writer_db(), async |txn| {
        for entity_id in 1..=count {
            let outcome = store
                .create_in(
                    txn,
                    AuditLogCreate {
                        idempotency_key: aster_forge_utils::idempotency_key::IdempotencyKey::parse(
                            &format!("test:export:{}", uuid::Uuid::new_v4()),
                        )
                        .unwrap(),
                        user_id: 0,
                        action: action.as_str().to_string(),
                        entity_type: AuditEntityType::MinecraftTexture.as_str().to_string(),
                        entity_id: Some(entity_id),
                        entity_name: Some(format!("texture {entity_id}")),
                        details: None,
                        ip_address: None,
                        user_agent: None,
                    },
                )
                .await?;
            assert!(matches!(
                outcome,
                aster_forge_audit::AuditLogCreateOutcome::Created(_)
            ));
        }
        Ok::<_, aster_forge_audit::AuditLogStoreError>(())
    })
    .await
    .expect("test audit entries should insert");
}

fn line_count(chunk: &[u8]) -> usize {
    chunk.iter().filter(|byte| **byte == b'\n').count()
}

/// Three pages arrive as three chunks after the header, each holding at most
/// one page: the export never builds the whole table in memory.
#[tokio::test]
async fn the_export_streams_one_chunk_per_page_newest_first() {
    // A clock that stands still: the store dates every row with one timestamp.
    let clock = std::sync::Arc::new(aster_forge_utils::time::ManualClock::new(wall_now()));
    let state = setup_state_from_db(memory_database_with_clock(clock).await).await;
    let batch = i64::try_from(AUDIT_CSV_BATCH_SIZE).unwrap();
    insert_entries(&state, 2 * batch + 1, AuditAction::MinecraftTextureUpload).await;

    let download = prepare_csv_export(&state, &unfiltered()).await.unwrap();
    assert_eq!(download.total(), 2 * AUDIT_CSV_BATCH_SIZE + 1);
    let chunks = download
        .into_stream()
        .map(|chunk| chunk.expect("every chunk should read"))
        .collect::<Vec<_>>()
        .await;

    assert_eq!(chunks.len(), 4, "the header, then one chunk per page");
    assert!(chunks[0].starts_with("\u{feff}id,created_at,".as_bytes()));
    assert_eq!(line_count(&chunks[0]), 1);
    let page = usize::try_from(AUDIT_CSV_BATCH_SIZE).unwrap();
    assert_eq!(
        chunks[1..]
            .iter()
            .map(|chunk| line_count(chunk))
            .collect::<Vec<_>>(),
        [page, page, 1]
    );
    // Newest first: one timestamp for every row, so ids break the tie downwards.
    let ids = chunks[1..]
        .iter()
        .flat_map(|chunk| {
            std::str::from_utf8(chunk)
                .unwrap()
                .lines()
                .map(str::to_owned)
        })
        .map(|line| line.split(',').next().unwrap().parse::<i64>().unwrap())
        .collect::<Vec<_>>();
    assert!(ids.windows(2).all(|pair| pair[0] > pair[1]), "ids descend");
}

#[tokio::test]
async fn filters_select_the_exported_rows() {
    let state = crate::runtime::test_support::setup_state().await;
    insert_entries(&state, 3, AuditAction::MinecraftTextureUpload).await;
    insert_entries(&state, 2, AuditAction::MinecraftTextureDelete).await;

    let filters = AuditLogFilters {
        action: Some(AuditAction::MinecraftTextureDelete.as_str().to_string()),
        entity_id: Some(2),
        ..unfiltered()
    };
    let download = prepare_csv_export(&state, &filters).await.unwrap();
    assert_eq!(download.total(), 1);
    let body = download
        .into_stream()
        .map(|chunk| chunk.unwrap())
        .collect::<Vec<_>>()
        .await
        .concat();
    let text = std::str::from_utf8(&body).unwrap();
    let rows = text.lines().skip(1).collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0].contains(",minecraft_texture_delete,minecraft_texture,2,texture 2,"),
        "{}",
        rows[0]
    );
}

#[test]
fn the_row_limit_is_inclusive() {
    assert!(ensure_export_size(AUDIT_CSV_EXPORT_MAX_ROWS).is_ok());
    let error = ensure_export_size(AUDIT_CSV_EXPORT_MAX_ROWS + 1).unwrap_err();
    assert_eq!(error.code(), AsterError::validation_error("").code());
}
