#![expect(
    clippy::indexing_slicing,
    reason = "Tests index freshly read query rows with known column counts."
)]

use std::collections::BTreeMap;

use sea_orm_migration::SchemaManager;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use crate::Migrator;
use crate::secrets::{SealedSecretSubject, SealedSetting};
use crate::test_support::{secret_keys, seeded_database, system_clock};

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

/// The audit rows as `(id, user, action, entity type, entity id, entity name, details, created)`.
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

/// MANIFEST §11–14 hold after the upgrade on the restored copy.
#[tokio::test]
#[ignore = "needs a restored pre-adoption database: scripts/check-seeded-adoption.sh"]
async fn seeded_database_imports_the_infrastructure_tables() {
    let db = seeded_database().await;
    let audit_before = audit(&db, "audit_logs").await;
    let mut config_before = config(&db, "system_config").await;
    let outbox_before = outbox(&db, "mail_outbox").await;
    assert_eq!(audit_before.len(), 140, "MANIFEST §12");
    assert_eq!(config_before.len(), 106, "MANIFEST §13");
    assert_eq!(outbox_before.len(), 14, "MANIFEST §11");

    Migrator::run(&db, system_clock(), &secret_keys())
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

    // §12: every audit row, with its action, actor, entity and timestamp.
    assert_eq!(audit(&db, "aster_forge_audit_logs").await, audit_before);

    // §13: every key keeps its value, the changed ones included. The only key added is the
    // outbox retention: an existing installation keeps its outbox rows forever, as master did
    // (`m20261210_000006_legacy_maintenance_settings`). The signing key is stored sealed now and
    // opens to the same PEM, so signatures still verify against the unchanged public key the
    // metadata publishes (the SMTP password is not set: it stays empty).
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
    let sealed = config_after.remove(signing_key).unwrap();
    let mut expected = config_before.clone();
    let plaintext = expected.remove(signing_key).unwrap();
    assert!(
        plaintext.contains("PRIVATE KEY"),
        "the seeded key is a plaintext PEM"
    );
    assert!(!sealed.contains("PRIVATE KEY"));
    let opened = secret_keys()
        .open(
            &SealedSecretSubject::Setting(SealedSetting::SignaturePrivateKey),
            &sealed,
        )
        .unwrap();
    assert_eq!(opened, plaintext);
    assert_eq!(config_after, expected);
    assert_eq!(
        config_after
            .get(SealedSetting::SmtpPassword.key())
            .map(String::as_str),
        Some("")
    );
    for (key, value) in [
        ("branding_title", "Seed Craft Test Site"),
        ("auth_allow_user_registration", "true"),
        ("auth_register_activation_enabled", "false"),
        ("auth_local_email_blocklist", "[\"blocked.example.org\"]"),
        ("mail_outbox_dispatch_interval_secs", "2"),
    ] {
        assert_eq!(
            config_after.get(key).map(String::as_str),
            Some(value),
            "{key}"
        );
    }

    // §11: the processing row (12) and the unsent link mails (invitations 11 and 13, Kate's
    // reset 14) are dropped; every other row keeps its status, attempts, schedule and payload.
    let kept: Vec<_> = outbox_before
        .into_iter()
        .filter(|row| !matches!(row[0].as_deref(), Some("11" | "12" | "13" | "14")))
        .collect();
    assert_eq!(kept.len(), 10);
    assert_eq!(outbox(&db, "aster_forge_mail_outbox").await, kept);

    // §14: the expired lease is gone; the schedule moved to the reverse-DNS namespace.
    let backend = db.get_database_backend();
    let leases = rows(
        &db,
        &format!(
            "SELECT {} FROM aster_forge_runtime_leases",
            text(backend, "COUNT(*)")
        ),
        1,
    )
    .await;
    assert_eq!(leases, vec![vec![Some("0".to_owned())]]);
    let scheduled = rows(&db, "SELECT namespace FROM aster_forge_scheduled_tasks", 1).await;
    assert_eq!(scheduled.len(), 10);
    assert!(
        scheduled
            .iter()
            .all(|row| row[0].as_deref() == Some("com.astercosm.yggdrasil")),
        "{scheduled:?}"
    );

    // §14: the preview tasks (3 and 4 succeeded, 17 pending) move to the product's namespace
    // with their status and token; the 14 scheduled-run history rows are not copied.
    // The order names the table: on PostgreSQL the cast's output column is also called `id`.
    let tasks = rows(
        &db,
        &format!(
            "SELECT {}, namespace, kind, status, {} FROM aster_forge_tasks ORDER BY aster_forge_tasks.id",
            text(backend, "id"),
            text(backend, "processing_token")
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

    // A restart finds nothing left to import, and the sealed key stays byte for byte.
    Migrator::run(&db, system_clock(), &secret_keys())
        .await
        .unwrap();
    assert_eq!(
        config(&db, "aster_forge_system_config")
            .await
            .get(signing_key),
        Some(&sealed)
    );
    db.close().await.unwrap();
}
