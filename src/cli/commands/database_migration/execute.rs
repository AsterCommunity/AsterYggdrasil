//! Offline migration orchestration with read-only preview and resumable apply.
use super::model::VerificationReport;
use super::{
    apply::execute_apply_mode,
    args::DatabaseMigrateArgs,
    checkpoint::update_checkpoint,
    model::{
        ApplyModeContext, DatabaseEndpointReport, DatabaseMigrationReport, MigrationMode,
        ResumeReport, StageReport, TotalsReport,
    },
    plan::{load_source_plans, plans_to_reports, total_source_rows},
    progress::ProgressReporter,
    schema::validate_backends,
    verify::{verification_message, verification_ready, verify_target},
};
use crate::cli::common::database::{
    DatabaseAccess, backend_name, connect_database, pending_migrations, redact_database_url,
    same_database_endpoint,
};
use crate::errors::{AsterError, Result};
use std::future::Future;
use std::time::Instant;

/// Executes an end-to-end cross-database migration or verification flow.
pub async fn execute_database_migration(
    args: &DatabaseMigrateArgs,
) -> Result<DatabaseMigrationReport> {
    if args.dry_run && args.verify_only {
        return Err(AsterError::validation_error(
            "dry-run and verify-only cannot be enabled at the same time",
        ));
    }

    if same_database_endpoint(&args.source_database_url, &args.target_database_url) {
        return Err(AsterError::validation_error(
            "source and target must refer to different database endpoints",
        ));
    }

    let mode = if args.dry_run {
        MigrationMode::DryRun
    } else if args.verify_only {
        MigrationMode::VerifyOnly
    } else {
        MigrationMode::Apply
    };

    let started_at = Instant::now();
    let progress = ProgressReporter::new();
    let source_db = connect_database(&args.source_database_url, DatabaseAccess::ReadOnly).await?;
    // The CLI opens its own connections (read-only source, one session each), so Forge's
    // `DatabaseOpen::open` and its server check do not run: run the check here, on each server,
    // before anything else does. Its refusal (MySQL older than Forge's minimum, MariaDB, TiDB, a
    // statement binary log) carries Forge's text.
    aster_forge_db::check_server(&source_db).await?;
    let target_db = if args.dry_run || args.verify_only {
        connect_database(&args.target_database_url, DatabaseAccess::ReadOnly).await?
    } else {
        connect_database(&args.target_database_url, DatabaseAccess::ReadWrite).await?
    };
    let source_backend = source_db.get_database_backend();
    let target_backend = target_db.get_database_backend();
    validate_backends(source_backend, target_backend)?;
    aster_forge_db::check_server(&target_db).await?;
    crate::cli::common::database::reject_connected_same_database(&source_db, &target_db).await?;
    let source_pending = pending_migrations(&source_db).await?;
    if !source_pending.is_empty() {
        return Err(AsterError::validation_error(format!(
            "source database has pending migrations: {}",
            source_pending.join(", ")
        )));
    }
    let source_plans = load_source_plans(&source_db).await?;
    let source_rows_total = total_source_rows(&source_plans);
    let target_pending_before = pending_migrations(&target_db).await?;
    if matches!(mode, MigrationMode::Apply) {
        // The schema is prepared before the target lock is taken: Forge's
        // migration lock opens its own session from the connection's pool
        // options, which the lock session's single-session guard refuses.
        // The target is checked first, so a non-empty target is refused
        // before anything changes it. Forge's migration lock serializes this
        // run with any other migration run on the target; the target lock
        // below then serializes the copy. Servers must be stopped.
        let migration_key =
            super::checkpoint::resolved_migration_key(args, &source_db, &target_db).await?;
        super::checkpoint::preflight_target(&target_db, &source_plans, &migration_key).await?;
        progress.stage("structure_prepare", "preparing target schema");
        aster_yggdrasil_migration::Migrator::run(
            &target_db,
            crate::runtime::clock::system_clock(),
            &aster_yggdrasil_migration::secrets::SecretKeys::new(args.master_key.clone()),
        )
        .await
        .map_err(|error| crate::db::runtime::migration_error(&error))?;
    }
    let target_lock = if matches!(mode, MigrationMode::Apply) {
        let lock_options = super::lock::TargetLockOptions::from_database(&target_db);
        if target_backend != sea_orm::DbBackend::Sqlite {
            target_db.clone().close().await.map_err(|_| {
                AsterError::database_operation("failed to close target preflight connection")
            })?;
        }
        Some(
            super::lock::TargetLock::acquire_with_options(
                target_backend,
                lock_options,
                &args.target_database_url,
            )
            .await?,
        )
    } else {
        None
    };

    let target_db = target_lock
        .as_ref()
        .and_then(|lock| lock.database.as_ref())
        .unwrap_or(&target_db);

    let operation = async {
        crate::cli::common::database::reject_connected_same_database(&source_db, target_db).await?;
        let migration_key =
            super::checkpoint::resolved_migration_key(args, &source_db, target_db).await?;

        progress.stage(
            "preflight",
            format!(
                "source={} target={} pending_source=0 pending_target={}",
                backend_name(source_backend),
                backend_name(target_backend),
                target_pending_before.len()
            ),
        );

        let mut stages = vec![StageReport {
            name: "preflight",
            status: "ok",
            message: format!(
                "source={} target={} pending_source=0 pending_target={}",
                backend_name(source_backend),
                backend_name(target_backend),
                target_pending_before.len()
            ),
        }];
        let mut table_reports = plans_to_reports(&source_plans);
        let mut verification = VerificationReport::default();
        let mut ready_to_cutover = false;
        let mut target_pending_after = target_pending_before.clone();
        let resume = ResumeReport::disabled();

        match mode {
            MigrationMode::DryRun => {
                super::checkpoint::preflight_target(target_db, &source_plans, &migration_key)
                    .await?;
                progress.stage(
                    "structure_prepare",
                    if target_pending_before.is_empty() {
                        "target schema already matches current migrations".to_string()
                    } else {
                        format!(
                            "would apply {} pending migrations",
                            target_pending_before.len()
                        )
                    },
                );
                stages.push(StageReport {
                    name: "structure_prepare",
                    status: "planned",
                    message: if target_pending_before.is_empty() {
                        "target schema already matches current migrations".to_string()
                    } else {
                        format!(
                            "would apply {} pending migrations: {}",
                            target_pending_before.len(),
                            target_pending_before.join(", ")
                        )
                    },
                });
                stages.push(StageReport {
                    name: "data_copy",
                    status: "planned",
                    message: format!(
                        "would copy {} tables and {} rows",
                        source_plans.len(),
                        source_rows_total
                    ),
                });
                stages.push(StageReport {
                    name: "verification",
                    status: "skipped",
                    message: "dry-run does not mutate target or execute post-copy verification"
                        .to_string(),
                });
            }
            MigrationMode::VerifyOnly => {
                if !target_pending_before.is_empty() {
                    return Err(AsterError::validation_error(format!(
                        "verify-only requires target schema to be current, pending migrations: {}",
                        target_pending_before.join(", ")
                    )));
                }

                progress.stage(
                    "structure_prepare",
                    "target schema is current; verify-only skips migrations",
                );
                stages.push(StageReport {
                    name: "structure_prepare",
                    status: "ok",
                    message: "target schema is current; verify-only skips migrations".to_string(),
                });
                stages.push(StageReport {
                    name: "data_copy",
                    status: "skipped",
                    message: "verify-only skips data copy".to_string(),
                });

                verification = verify_target(&source_db, target_db, &source_plans).await?;
                ready_to_cutover = verification_ready(&verification);
                match super::checkpoint::verify_checkpoint_state(target_db, &migration_key).await? {
                    super::checkpoint::VerifyCheckpointState::None => {}
                    super::checkpoint::VerifyCheckpointState::Incomplete => {
                        ready_to_cutover = false;
                        stages.push(StageReport {
                            name: "resume",
                            status: "attention",
                            message: "incomplete migration checkpoint; rerun apply to finish sequence reset and checkpoint finalization".into(),
                        });
                    }
                    super::checkpoint::VerifyCheckpointState::Superseded => {
                        ready_to_cutover = false;
                        stages.push(StageReport {
                            name: "resume",
                            status: "attention",
                            message: "migration checkpoint was superseded; this source cannot resume against the same target; use a fresh empty target to migrate it".into(),
                        });
                    }
                }
                super::verify::populate_report_counts(&verification, &mut table_reports)?;
                ready_to_cutover &= verification_ready(&verification);
                progress.stage(
                    "verification",
                    verification_message(&verification, ready_to_cutover),
                );
                stages.push(StageReport {
                    name: "verification",
                    status: if ready_to_cutover { "ok" } else { "attention" },
                    message: verification_message(&verification, ready_to_cutover),
                });
            }
            MigrationMode::Apply => {
                let apply = execute_apply_mode(ApplyModeContext {
                    args,
                    migration_key: &migration_key,
                    source_db: &source_db,
                    target_db,
                    source_plans: &source_plans,
                    table_reports: &mut table_reports,
                    target_pending_before: &target_pending_before,
                    progress: &progress,
                })
                .await?;
                target_pending_after = apply.target_pending_after;
                verification = apply.verification;
                ready_to_cutover = apply.ready_to_cutover;
                stages.extend(apply.stages);

                let report = DatabaseMigrationReport {
                    mode,
                    ready_to_cutover,
                    rolled_back: false,
                    source: DatabaseEndpointReport {
                        database_url: redact_database_url(&args.source_database_url),
                        backend: backend_name(source_backend).to_string(),
                        pending_migrations: source_pending.clone(),
                    },
                    target: DatabaseEndpointReport {
                        database_url: redact_database_url(&args.target_database_url),
                        backend: backend_name(target_backend).to_string(),
                        pending_migrations: target_pending_after.clone(),
                    },
                    stages: stages.clone(),
                    tables: table_reports.clone(),
                    verification: verification.clone(),
                    totals: TotalsReport {
                        tables: source_plans.len(),
                        source_rows: source_rows_total,
                        target_rows: table_reports.iter().map(|report| report.target_rows).sum(),
                        copied_rows: table_reports.iter().map(|report| report.copied_rows).sum(),
                        duration_ms: started_at.elapsed().as_millis(),
                    },
                    resume: ResumeReport::from_checkpoint(&apply.checkpoint, apply.resumed),
                };

                let result_json = serde_json::to_string(&report).map_err(|error| {
                    AsterError::internal_error(format!(
                        "failed to serialize database migration report: {error}"
                    ))
                })?;
                let mut final_checkpoint = apply.checkpoint;
                final_checkpoint.result_json = Some(result_json);
                if let Err(error) = update_checkpoint(target_db, &final_checkpoint).await {
                    super::apply::mark_checkpoint_failed_best_effort(
                        target_db,
                        &mut final_checkpoint,
                        &error,
                    )
                    .await;
                    return Err(error);
                }
                return Ok(report);
            }
        }

        let report = DatabaseMigrationReport {
            mode,
            ready_to_cutover,
            rolled_back: false,
            source: DatabaseEndpointReport {
                database_url: redact_database_url(&args.source_database_url),
                backend: backend_name(source_backend).to_string(),
                pending_migrations: source_pending,
            },
            target: DatabaseEndpointReport {
                database_url: redact_database_url(&args.target_database_url),
                backend: backend_name(target_backend).to_string(),
                pending_migrations: target_pending_after,
            },
            stages,
            tables: table_reports.clone(),
            verification,
            totals: TotalsReport {
                tables: source_plans.len(),
                source_rows: source_rows_total,
                target_rows: table_reports.iter().map(|report| report.target_rows).sum(),
                copied_rows: table_reports.iter().map(|report| report.copied_rows).sum(),
                duration_ms: started_at.elapsed().as_millis(),
            },
            resume,
        };

        Ok(report)
    };
    let result = operation.await;
    if let Some(db) = target_lock.and_then(|lock| lock.database) {
        keep_result_through_close(result, db.close()).await
    } else {
        result
    }
}

/// The operation's result wins over the lock-session tail: a failed close is
/// a cleanup warning, never a replacement for the migration outcome (the
/// `runtime::shutdown` discipline). The close cannot fail through sea-orm's
/// drivers today, so the testable form takes the close explicitly.
async fn keep_result_through_close<T>(
    result: Result<T>,
    close: impl Future<Output = std::result::Result<(), sea_orm::DbErr>>,
) -> Result<T> {
    if let Err(error) = close.await {
        tracing::warn!(%error, "failed to close target migration lock session");
    }
    result
}

#[cfg(test)]
mod tests;
