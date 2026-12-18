#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use aster_forge_audit::AUDIT_CSV_BATCH_SIZE;
use futures::TryStreamExt as _;

use super::super::context::AuditContext;
use super::super::filters::AuditLogFilters;
use super::super::manager::log;
use super::super::query::flush_audit_writer;
use super::{csv_chunks, export_csv};
use crate::runtime::{AppState, test_support};
use aster_yggdrasil_model::types::audit::{AuditAction, AuditEntityType};

const HEADER: &str = "id,created_at,actor_user_id,actor_username,action,entity_type,entity_id,\
                      entity_name,details,ip_address,user_agent,truncated\r\n";

/// Records `count` config updates by `ctx`, entity ids from 1, and flushes the writer.
async fn record_config_updates(state: &AppState, ctx: &AuditContext, count: i64, name: &str) {
    for entity_id in 1..=count {
        log(
            state,
            ctx,
            AuditAction::ConfigUpdate,
            AuditEntityType::SystemConfig,
            Some(entity_id),
            Some(name),
            None,
        )
        .await;
    }
    flush_audit_writer(state.audit_writer()).await;
}

/// The export's chunks, as text.
async fn chunks(state: &AppState, filters: &AuditLogFilters) -> Vec<String> {
    let export = export_csv(state, filters).await.unwrap();
    csv_chunks(export)
        .map_ok(|chunk| String::from_utf8(chunk).unwrap())
        .try_collect()
        .await
        .unwrap()
}

fn config_updates() -> AuditLogFilters {
    AuditLogFilters {
        action: Some(AuditAction::ConfigUpdate.as_str().to_owned()),
        ..AuditLogFilters::default()
    }
}

#[tokio::test]
async fn each_page_of_rows_is_its_own_chunk_after_the_header() {
    let state = test_support::setup_state().await;
    let rows = i64::try_from(AUDIT_CSV_BATCH_SIZE).unwrap() + 1;
    record_config_updates(&state, &AuditContext::system(), rows, "branding_title").await;

    let chunks = chunks(&state, &config_updates()).await;

    assert_eq!(chunks.len(), 3, "the header, a full page, the last row");
    assert_eq!(chunks[0], HEADER);
    assert_eq!(
        chunks[1].matches("\r\n").count(),
        usize::try_from(AUDIT_CSV_BATCH_SIZE).unwrap()
    );
    assert_eq!(chunks[2].matches("\r\n").count(), 1);
    // Newest first: the last page holds the first record.
    assert!(
        chunks[2].contains(",config_update,system_config,1,branding_title,"),
        "{}",
        chunks[2]
    );
}

#[tokio::test]
async fn the_filters_select_the_exported_rows() {
    let state = test_support::setup_state().await;
    record_config_updates(&state, &AuditContext::system(), 3, "branding_title").await;
    log(
        &state,
        &AuditContext::system(),
        AuditAction::ConfigDelete,
        AuditEntityType::SystemConfig,
        Some(2),
        Some("branding_title"),
        None,
    )
    .await;
    flush_audit_writer(state.audit_writer()).await;

    let filters = AuditLogFilters {
        entity_id: Some(2),
        ..config_updates()
    };
    let chunks = chunks(&state, &filters).await;

    assert_eq!(chunks.len(), 2, "the header and one page");
    let rows: Vec<&str> = chunks[1].split_terminator("\r\n").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(
        rows[0].contains(",0,,config_update,system_config,2,branding_title,"),
        "a system event has actor 0 and no username: {}",
        rows[0]
    );
}

#[tokio::test]
async fn an_export_that_matches_nothing_is_the_header_alone() {
    let state = test_support::setup_state().await;

    assert_eq!(chunks(&state, &config_updates()).await, [HEADER]);
}

#[tokio::test]
async fn text_cells_are_neutralized_against_formulas() {
    let state = test_support::setup_state().await;
    let ctx = AuditContext {
        user_id: 0,
        ip_address: Some("+1".to_owned()),
        user_agent: Some("@SUM(1)".to_owned()),
    };
    log(
        &state,
        &ctx,
        AuditAction::ConfigUpdate,
        AuditEntityType::SystemConfig,
        Some(1),
        Some("=HYPERLINK(\"x\")"),
        Some(serde_json::json!({ "value": "-1" })),
    )
    .await;
    flush_audit_writer(state.audit_writer()).await;

    let chunks = chunks(&state, &config_updates()).await;

    let row = &chunks[1];
    assert!(
        row.contains(",\"'=HYPERLINK(\"\"x\"\")\","),
        "the entity name is neutralized and quoted: {row}"
    );
    assert!(
        row.contains(",'+1,'@SUM(1),"),
        "the request fields are neutralized: {row}"
    );
    assert!(
        row.contains(",\"{\"\"value\"\":\"\"-1\"\"}\","),
        "the details JSON is quoted as written: {row}"
    );
}
