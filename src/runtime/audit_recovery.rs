//! Preserve unconfirmed audit records for operator reconciliation on failed drain.
//!
//! Forge owns the recovery-file mechanics (`aster_forge_audit::preserve_unconfirmed`);
//! this module only binds the shutdown tail to the product's owned audit writer. The
//! owned runtime has completed cleanup before this is called. Never replay these
//! records automatically: an interrupted commit may already be present in the DB. The
//! operator reconciles a file with `aster_forge_audit::recovered` and
//! `AuditLogStore::create_many`, which finds the entries an unknown commit already stored
//! and keeps each record's original time.

use std::{io, path::Path};

use aster_forge_audit::AuditWriter;

use crate::services::ops::audit::runtime::AUDIT_DRAIN_TIMEOUT;

/// Private directory that receives unconfirmed audit records for operator
/// reconciliation. Forge creates it owner-only and never replays its contents.
pub(super) fn recovery_directory() -> std::path::PathBuf {
    Path::new(crate::utils::paths::DEFAULT_DATA_DIR).join("audit-recovery")
}

/// Stops the writer, preserves any unconfirmed records, and returns the service result.
pub(super) async fn finish_audit(
    result: io::Result<()>,
    writer: &AuditWriter,
    directory: &Path,
) -> io::Result<()> {
    aster_forge_audit::finish_audit(result, writer, directory, AUDIT_DRAIN_TIMEOUT).await
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{finish_audit, recovery_directory};
    use crate::services::ops::audit::AuditEntityType;
    use aster_forge_audit::AuditLogCreate;
    use aster_forge_audit::AuditWriter;

    async fn failed_writer() -> AuditWriter {
        let writer = AuditWriter::new(crate::runtime::test_support::broken_audit_store().await);
        writer.start().await.unwrap();
        writer
            .record(AuditLogCreate {
                idempotency_key: aster_forge_utils::idempotency_key::IdempotencyKey::parse(
                    "test:recovery",
                )
                .unwrap(),
                user_id: 0,
                action: "server_shutdown".into(),
                entity_type: AuditEntityType::SystemConfig.as_str().into(),
                entity_id: None,
                entity_name: Some("original name".into()),
                details: Some(r#"{"safe":true}"#.into()),
                ip_address: None,
                user_agent: None,
            })
            .await
            .unwrap();
        assert!(
            writer
                .flush(tokio::time::Instant::now() + std::time::Duration::from_secs(5))
                .await
                .is_err()
        );
        writer
    }

    #[tokio::test]
    async fn clean_writer_preserves_a_successful_runtime() {
        let directory = aster_forge_test::temp::TestTempDir::new("audit-recovery-clean");
        let writer = AuditWriter::new(
            crate::runtime::test_support::memory_database()
                .await
                .stores
                .audit_logs,
        );
        writer.start().await.unwrap();

        finish_audit(Ok(()), &writer, directory.path())
            .await
            .expect("a clean drain should preserve success");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn clean_writer_preserves_the_original_runtime_error() {
        let directory = aster_forge_test::temp::TestTempDir::new("audit-recovery-error");
        let writer = AuditWriter::new(
            crate::runtime::test_support::memory_database()
                .await
                .stores
                .audit_logs,
        );
        writer.start().await.unwrap();

        let error = finish_audit(
            Err(io::Error::other("original runtime failure")),
            &writer,
            directory.path(),
        )
        .await
        .expect_err("the original runtime error should be returned");
        assert_eq!(error.to_string(), "original runtime failure");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn failed_drain_preserves_originals_in_private_unique_files() {
        let temp = aster_forge_test::temp::TestTempDir::new("audit-recovery-failed");
        // Forge recovery files open every path component with NOFOLLOW, so the
        // target must be fully resolved (macOS /var is a symlink).
        let directory = temp.path().canonicalize().unwrap().join("audit-recovery");
        let writer = failed_writer().await;

        let error = finish_audit(Ok(()), &writer, &directory)
            .await
            .expect_err("unconfirmed records must fail the shutdown tail");
        assert!(
            error.to_string().contains("unconfirmed audit records"),
            "{error}"
        );
        let recovery_dir = &directory;
        let entries: Vec<_> = std::fs::read_dir(recovery_dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        assert_eq!(
            entries.len(),
            1,
            "each failed drain writes exactly one unique recovery file"
        );
        let file_name = entries[0].file_name();
        assert!(
            file_name.to_string_lossy().starts_with("audit-"),
            "recovery files use unique audit-{{uuid}}.json names: {file_name:?}"
        );
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(entries[0].path()).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o600, "recovery files stay private");
            let directory_mode = std::fs::metadata(recovery_dir).unwrap().permissions();
            assert_eq!(
                directory_mode.mode() & 0o777,
                0o700,
                "the recovery directory stays owner-only"
            );
        }
        let payload = std::fs::read_to_string(entries[0].path()).unwrap();
        assert!(
            payload.contains(r#""requires_database_reconciliation": true"#),
            "the envelope must demand manual reconciliation"
        );
        assert!(payload.contains("original name"), "records are preserved");
        // The operator's reconciliation path reads the file back as records with their time.
        let records = aster_forge_audit::recovered(&entries[0].path())
            .expect("the recovery file should read back");
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].request().entity_name.as_deref(),
            Some("original name")
        );
        assert!(
            !error.to_string().contains("safe"),
            "driver errors and payloads stay out of the public error"
        );
    }

    #[test]
    fn recovery_directory_stays_under_the_product_data_dir() {
        // The tail resolves this path relative to the process working directory,
        // matching the crash-log and SQLite data conventions.
        assert_eq!(
            recovery_directory(),
            std::path::Path::new("data").join("audit-recovery")
        );
    }
}
