#![expect(
    clippy::indexing_slicing,
    reason = "Tests index freshly read query rows with known column counts."
)]

use std::collections::BTreeMap;

use aster_forge_db_migration::testing::ProductMigrationStop;
use aster_forge_utils::time::ManualClock;
use chrono::{DateTime, Utc};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use crate::adoption_fixture::{self, FIRST_INFRASTRUCTURE_IMPORT, LEGACY_SIGNING_KEY_PEM};
use crate::secrets::{SealedSecretSubject, SealedSetting};
use crate::test_support::{migrate_until, secret_keys, test_database};

/// The instant every fixture row is stamped with, and what the migration's own clock reads:
/// fixed, so the run is byte-deterministic.
fn fixture_time() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-06-01T12:00:00Z")
        .expect("the fixture instant parses")
        .with_timezone(&Utc)
}

/// `column` as text on every backend, so stored values compare exactly across the import.
fn text(backend: DatabaseBackend, column: &str) -> String {
    if backend == DatabaseBackend::MySql {
        format!("CAST({column} AS CHAR)")
    } else {
        format!("CAST({column} AS TEXT)")
    }
}

/// Every row of `sql` as a list of optional texts, in the query's order.
async fn rows(db: &DatabaseConnection, sql: &str, columns: usize) -> Vec<Vec<Option<String>>> {
    db.query_all_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .into_iter()
        .map(|row| {
            (0..columns)
                .map(|index| row.try_get_by_index::<Option<String>>(index).unwrap())
                .collect()
        })
        .collect()
}

/// The audit rows as `(id, user, action, entity type, entity id, entity name, details, request
/// address, request agent, created)`.
async fn audit(db: &DatabaseConnection, table: &str) -> Vec<Vec<Option<String>>> {
    let backend = db.get_database_backend();
    let columns = [
        "id",
        "user_id",
        "action",
        "entity_type",
        "entity_id",
        "entity_name",
        "details",
        "ip_address",
        "user_agent",
        "created_at",
    ];
    let select = columns
        .iter()
        .map(|column| text(backend, column))
        .collect::<Vec<_>>()
        .join(", ");
    rows(
        db,
        &format!("SELECT {select} FROM {table} ORDER BY id"),
        columns.len(),
    )
    .await
}

/// The configuration as `key -> value`.
async fn config(db: &DatabaseConnection, table: &str) -> BTreeMap<String, String> {
    let quoted = if db.get_database_backend() == DatabaseBackend::MySql {
        "`key`"
    } else {
        "\"key\""
    };
    rows(db, &format!("SELECT {quoted}, value FROM {table}"), 2)
        .await
        .into_iter()
        .map(|row| (row[0].clone().unwrap(), row[1].clone().unwrap()))
        .collect()
}

/// The outbox rows as `(id, template, status, attempts, next attempt, payload)`.
async fn outbox(db: &DatabaseConnection, table: &str) -> Vec<Vec<Option<String>>> {
    let backend = db.get_database_backend();
    let select = [
        "id",
        "template_code",
        "status",
        "attempt_count",
        "next_attempt_at",
        "payload_json",
    ]
    .iter()
    .map(|column| text(backend, column))
    .collect::<Vec<_>>()
    .join(", ");
    rows(db, &format!("SELECT {select} FROM {table} ORDER BY id"), 6).await
}

async fn has_table(db: &DatabaseConnection, table: &str) -> bool {
    SchemaManager::new(db).has_table(table).await.unwrap()
}

/// The scheduled-task rows as `(name, display name, next run)`, in name order. The namespace
/// moves to the reverse-DNS form and the legacy numeric task id becomes Forge's
/// `namespace:name` key, so both are asserted through [`scheduled_ids`] instead.
async fn scheduled(db: &DatabaseConnection, table: &str) -> Vec<Vec<Option<String>>> {
    let backend = db.get_database_backend();
    rows(
        db,
        &format!(
            "SELECT task_name, display_name, {} FROM {table} ORDER BY task_name",
            text(backend, "next_run_at"),
        ),
        3,
    )
    .await
}

/// The `(namespace, task id)` pair of every scheduled task, in id order.
async fn scheduled_ids(db: &DatabaseConnection, table: &str) -> Vec<(String, String)> {
    let backend = db.get_database_backend();
    db.query_all_raw(Statement::from_string(
        backend,
        format!("SELECT namespace, task_id FROM {table} ORDER BY task_id"),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get_by_index::<String>(0).unwrap(),
            row.try_get_by_index::<String>(1).unwrap(),
        )
    })
    .collect()
}

/// The synthetic pre-adoption database of the fixture, before the first infrastructure import.
async fn fixture_database(
    prefix: &str,
) -> (aster_forge_test::database::TestDatabase, DatabaseConnection) {
    let database = test_database(prefix).await;
    let db = database.connect().await;
    migrate_until(
        &db,
        ProductMigrationStop::Before(FIRST_INFRASTRUCTURE_IMPORT),
    )
    .await;
    adoption_fixture::write_infrastructure_fixture(&db, fixture_time()).await;
    (database, db)
}

/// The upgrade imports every infrastructure table on the synthetic pre-adoption database: audit
/// rows, settings, outbox mail and scheduled tasks arrive byte for byte (the sealed signing key
/// included, which opens to the original PEM), the rows the adoption ends on purpose (processing
/// mail, dead-link mail, the expired lease, the scheduled-run history) are not copied, and a
/// second run changes nothing.
#[tokio::test]
async fn the_upgrade_imports_the_infrastructure_tables_byte_for_byte() {
    let (database, db) = fixture_database("ygg_infra_adoption").await;
    let audit_before = audit(&db, "audit_logs").await;
    let mut config_before = config(&db, "system_config").await;
    let outbox_before = outbox(&db, "mail_outbox").await;
    let scheduled_before = scheduled(&db, "scheduled_tasks").await;
    assert_eq!(audit_before.len(), 4, "the fixture wrote four audit rows");
    assert_eq!(
        config_before.len(),
        9,
        "the fixture wrote nine stored settings"
    );
    assert_eq!(outbox_before.len(), 7, "the fixture wrote seven mails");

    let keys = secret_keys();
    let at = fixture_time();
    let clock = aster_forge_db::clock::Clock::new(std::sync::Arc::new(ManualClock::new(at)));
    crate::Migrator::run(&db, clock.clone(), &keys)
        .await
        .unwrap();

    for legacy in [
        "audit_logs",
        "system_config",
        "mail_outbox",
        "runtime_leases",
        "scheduled_tasks",
        "background_tasks",
    ] {
        assert!(!has_table(&db, legacy).await, "{legacy} is dropped");
    }

    // Every audit row, with its action, actor, entity, request metadata and timestamp, arrived
    // as it was.
    assert_eq!(audit(&db, "aster_forge_audit_logs").await, audit_before);

    // Every key keeps its value, the changed ones included. The only key added is the outbox
    // retention: an existing installation keeps its outbox rows forever, as master did
    // (`m20261210_000006_legacy_maintenance_settings`). The signing key and the SMTP secret are
    // stored sealed now and open to the original bytes, so signatures still verify against the
    // unchanged public key the metadata publishes.
    let mut config_after = config(&db, "aster_forge_system_config").await;
    assert_eq!(
        config_after.remove("mail_outbox_retention_days").as_deref(),
        Some("0"),
        "an existing installation keeps its outbox rows"
    );
    // The finished-task retention moves from 24 hours to 1 day
    // (`m20261210_000007_import_background_tasks`).
    assert_eq!(
        config_before.remove("task_retention_hours").as_deref(),
        Some("24")
    );
    assert_eq!(
        config_after.remove("task_retention_days").as_deref(),
        Some("1")
    );
    let signing_key = SealedSetting::SignaturePrivateKey.key();
    let smtp = SealedSetting::SmtpPassword.key();
    let sealed_key = config_after.remove(signing_key).unwrap();
    let sealed_smtp = config_after.remove(smtp).unwrap();
    assert_ne!(sealed_key, LEGACY_SIGNING_KEY_PEM);
    assert!(
        !sealed_key.contains("PRIVATE KEY") && sealed_smtp != "smtp-s3cret \"quoted\" end",
        "both secrets are stored sealed"
    );
    assert_eq!(
        keys.open(
            &SealedSecretSubject::Setting(SealedSetting::SignaturePrivateKey),
            &sealed_key
        )
        .unwrap(),
        LEGACY_SIGNING_KEY_PEM
    );
    assert_eq!(
        keys.open(
            &SealedSecretSubject::Setting(SealedSetting::SmtpPassword),
            &sealed_smtp
        )
        .unwrap(),
        "smtp-s3cret \"quoted\" end"
    );
    assert_eq!(
        config_before.remove(smtp).as_deref(),
        Some("smtp-s3cret \"quoted\" end")
    );
    assert_eq!(
        config_before.remove(signing_key).as_deref(),
        Some(LEGACY_SIGNING_KEY_PEM)
    );
    assert_eq!(
        config_after
            .get("yggdrasil_signature_public_key")
            .map(String::as_str),
        Some(adoption_fixture::LEGACY_SIGNING_PUBLIC_KEY_PEM),
        "the published key is unchanged"
    );
    assert_eq!(config_after, config_before, "every other key is unchanged");

    // The processing row (5) and the dead-link mail (3, 4, 6, 7) are dropped; every other row
    // keeps its status, attempts, schedule and payload.
    let kept: Vec<_> = outbox_before
        .into_iter()
        .filter(|row| !matches!(row[0].as_deref(), Some("3" | "4" | "5" | "6" | "7")))
        .collect();
    assert_eq!(kept.len(), 2);
    assert_eq!(outbox(&db, "aster_forge_mail_outbox").await, kept);

    // The expired lease is gone.
    let leases = rows(
        &db,
        &format!(
            "SELECT {} FROM aster_forge_runtime_leases",
            text(db.get_database_backend(), "COUNT(*)")
        ),
        1,
    )
    .await;
    assert_eq!(leases, vec![vec![Some("0".to_owned())]]);

    // The schedule moved to the reverse-DNS namespace, whose `namespace:name` key replaces the
    // legacy numeric id; name, display name and next run arrive byte for byte.
    assert_eq!(
        scheduled(&db, "aster_forge_scheduled_tasks").await,
        scheduled_before
    );
    assert_eq!(
        scheduled_ids(&db, "aster_forge_scheduled_tasks").await,
        vec![
            (
                "com.astercosm.yggdrasil".to_owned(),
                "com.astercosm.yggdrasil:refresh_builtin_previews".to_owned()
            ),
            (
                "com.astercosm.yggdrasil".to_owned(),
                "com.astercosm.yggdrasil:texture_maintenance".to_owned()
            ),
        ]
    );

    // The preview tasks (3 and 4 succeeded, 17 pending) move to the product's namespace with
    // their status and token; the scheduled-run history row (99) is not copied.
    let tasks = rows(
        &db,
        &format!(
            "SELECT {}, namespace, kind, status, {} FROM aster_forge_tasks \
             ORDER BY aster_forge_tasks.id",
            text(db.get_database_backend(), "id"),
            text(db.get_database_backend(), "processing_token"),
        ),
        5,
    )
    .await;
    let task = |id: &str, status: &str, token: &str| {
        [
            id,
            "com.astercosm.yggdrasil",
            "texture_preview_generate",
            status,
            token,
        ]
        .map(|value| Some(value.to_owned()))
        .to_vec()
    };
    assert_eq!(
        tasks,
        vec![
            task("3", "succeeded", "1"),
            task("4", "succeeded", "1"),
            task("17", "pending", "0"),
        ]
    );

    // A restart finds nothing left to import, and the imported tables keep every byte: the
    // settings (the sealed key included), the audit rows and the kept mail as the first run
    // left them.
    let config_after_first = config(&db, "aster_forge_system_config").await;
    let audit_after_first = audit(&db, "aster_forge_audit_logs").await;
    let kept_after_first = outbox(&db, "aster_forge_mail_outbox").await;
    crate::Migrator::run(&db, clock, &keys).await.unwrap();
    assert_eq!(
        config(&db, "aster_forge_system_config").await,
        config_after_first,
    );
    assert_eq!(
        audit(&db, "aster_forge_audit_logs").await,
        audit_after_first
    );
    assert_eq!(
        outbox(&db, "aster_forge_mail_outbox").await,
        kept_after_first
    );
    db.close().await.unwrap();
    database.cleanup().await;
}
