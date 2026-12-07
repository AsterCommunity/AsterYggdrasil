//! Runtime startup assembly.

/// Startup phases shared by every serve role.
pub mod common;

#[cfg(test)]
mod tests {
    use crate::runtime::test_support;

    #[tokio::test]
    async fn record_server_start_writes_audit_log() {
        let state = test_support::setup_state().await;

        crate::services::ops::audit::runtime::record_server_start(&state).await;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        state
            .audit_writer()
            .flush(deadline)
            .await
            .expect("audit writer flush should succeed");

        let page = crate::db::repository::audit_log_repo::find_with_filters_cursor(
            &state.forge_stores.audit_logs,
            crate::db::repository::audit_log_repo::AuditLogQuery {
                user_id: None,
                action: Some(
                    aster_yggdrasil_model::types::audit::AuditAction::ServerStart.as_str(),
                ),
                entity_type: None,
                entity_id: None,
                after: None,
                before: None,
                limit: 10,
                cursor: None,
            },
        )
        .await
        .expect("audit log query should succeed");
        assert_eq!(page.total, 1);
    }
}
