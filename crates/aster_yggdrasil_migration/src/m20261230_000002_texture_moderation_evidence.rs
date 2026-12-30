//! Keep texture moderation evidence independent of the texture asset row (#114).
//!
//! Review rounds and reports used to disappear with the texture they referred
//! to: rounds were deleted explicitly by the deletion gateway and reports
//! cascaded through `fk_texture_reports_texture`. This migration:
//!
//! 1. snapshots the content identity and display metadata (`texture_hash`,
//!    `texture_owner_user_id`, `texture_type`, `texture_model`,
//!    `texture_display_name`) onto both `texture_library_rounds` and
//!    `minecraft_texture_reports`, backfilled from the live asset/blob/wardrobe
//!    rows;
//! 2. drops the texture foreign keys from both tables so hard-deleting a
//!    texture no longer removes or blocks its moderation history;
//! 3. indexes pending reports by content identity so re-uploads and
//!    resubmissions can inherit unresolved reports.
//!
//! Physical blob storage stays hard-deleted when the last asset reference goes;
//! the snapshot is the evidence, not the bytes. Irreversible: rolling back
//! cannot restore deleted texture rows or re-create valid cascading keys.

use aster_forge_db_migration::ddl;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, Statement};

const REPORTS_TABLE: &str = "minecraft_texture_reports";
const ROUNDS_TABLE: &str = "texture_library_rounds";
const REPORTS_TEXTURE_FK: &str = "fk_texture_reports_texture";
const ROUNDS_TEXTURE_FK: &str = "fk_texture_library_rounds_texture";
const CONTENT_STATUS_INDEX: &str = "idx_minecraft_texture_reports_content_status";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let backend = manager.get_database_backend();
        if backend == DatabaseBackend::Sqlite {
            up_sqlite(manager).await
        } else if backend == DatabaseBackend::MySql || backend == DatabaseBackend::Postgres {
            up_server(manager, backend).await
        } else {
            Err(DbErr::BackendNotSupported {
                db: backend.as_str(),
                ctx: "texture moderation evidence migration",
            })
        }
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "moderation evidence made independent of texture rows is irreversible; restore a \
             pre-upgrade backup"
                .to_owned(),
        ))
    }
}

async fn up_server(manager: &SchemaManager<'_>, backend: DatabaseBackend) -> Result<(), DbErr> {
    for table in [ROUNDS_TABLE, REPORTS_TABLE] {
        for column in evidence_columns(backend, true) {
            let name = column.get_column_name();
            if !manager.has_column(table, &name).await? {
                manager
                    .alter_table(
                        Table::alter()
                            .table(Alias::new(table))
                            .add_column(column)
                            .to_owned(),
                    )
                    .await?;
            }
        }
        backfill_evidence(manager, table).await?;
        for column in evidence_columns(backend, false) {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(table))
                        .modify_column(column)
                        .to_owned(),
                )
                .await?;
        }
    }
    drop_texture_foreign_key(manager, backend, REPORTS_TABLE, REPORTS_TEXTURE_FK).await?;
    drop_texture_foreign_key(manager, backend, ROUNDS_TABLE, ROUNDS_TEXTURE_FK).await?;
    if !manager
        .has_index(REPORTS_TABLE, CONTENT_STATUS_INDEX)
        .await?
    {
        manager
            .create_index(
                Index::create()
                    .name(CONTENT_STATUS_INDEX)
                    .table(Alias::new(REPORTS_TABLE))
                    .col(Alias::new("texture_owner_user_id"))
                    .col(Alias::new("texture_hash"))
                    .col(Alias::new("status"))
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}

/// Evidence columns in add-order: nullable for the add/backfill step, or the
/// final NOT NULL definition for the tighten step.
fn evidence_columns(backend: DatabaseBackend, nullable: bool) -> Vec<ColumnDef> {
    let mut hash = ddl::binary_key(backend, "texture_hash", 128);
    let mut owner = ColumnDef::new(Alias::new("texture_owner_user_id"));
    owner.big_integer();
    let mut texture_type = ddl::short_text("texture_type", 16);
    let mut texture_model = ddl::short_text("texture_model", 16);
    if nullable {
        hash.null();
        owner.null();
        texture_type.null();
        texture_model.null();
    } else {
        hash.not_null();
        owner.not_null();
        texture_type.not_null();
        texture_model.not_null();
    }
    vec![
        hash.to_owned(),
        owner.to_owned(),
        texture_type.to_owned(),
        texture_model.to_owned(),
        ddl::short_text("texture_display_name", 96)
            .null()
            .to_owned(),
    ]
}

async fn backfill_evidence(manager: &SchemaManager<'_>, table: &str) -> Result<(), DbErr> {
    let backend = manager.get_database_backend();
    let evidence = format!(
        "texture_hash = (SELECT b.hash FROM minecraft_textures t JOIN minecraft_texture_blobs b \
           ON b.id = t.blob_id WHERE t.id = {table}.texture_id), \
         texture_owner_user_id = (SELECT t.user_id FROM minecraft_textures t \
           WHERE t.id = {table}.texture_id), \
         texture_type = (SELECT t.texture_type FROM minecraft_textures t \
           WHERE t.id = {table}.texture_id), \
         texture_model = (SELECT t.texture_model FROM minecraft_textures t \
           WHERE t.id = {table}.texture_id), \
         texture_display_name = (SELECT w.display_name FROM wardrobe_items w \
           WHERE w.texture_id = {table}.texture_id)"
    );
    manager
        .get_connection()
        .execute_raw(Statement::from_string(
            backend,
            format!("UPDATE {table} SET {evidence}"),
        ))
        .await?;
    Ok(())
}

async fn drop_texture_foreign_key(
    manager: &SchemaManager<'_>,
    backend: DatabaseBackend,
    table: &str,
    name: &str,
) -> Result<(), DbErr> {
    let sql = if backend == DatabaseBackend::MySql {
        format!(
            "SELECT COUNT(*) FROM information_schema.table_constraints \
             WHERE constraint_schema = DATABASE() AND table_name = '{table}' \
             AND constraint_name = '{name}' AND constraint_type = 'FOREIGN KEY'"
        )
    } else if backend == DatabaseBackend::Postgres {
        format!(
            "SELECT COUNT(*)::bigint FROM information_schema.table_constraints \
             WHERE constraint_schema = current_schema() AND table_name = '{table}' \
             AND constraint_name = '{name}' AND constraint_type = 'FOREIGN KEY'"
        )
    } else {
        return Err(DbErr::BackendNotSupported {
            db: backend.as_str(),
            ctx: "drop_texture_foreign_key",
        });
    };
    let row = manager
        .get_connection()
        .query_one_raw(Statement::from_string(backend, sql))
        .await?
        .ok_or_else(|| DbErr::Migration("foreign key count query returned no row".into()))?;
    let count: i64 = row.try_get_by_index(0)?;
    if count > 0 {
        manager
            .drop_foreign_key(
                ForeignKey::drop()
                    .name(name)
                    .table(Alias::new(table))
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}

async fn up_sqlite(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let reports_sql = sqlite_table_sql(manager, REPORTS_TABLE).await?;
    let rounds_sql = sqlite_table_sql(manager, ROUNDS_TABLE).await?;
    let reports_has_evidence = manager.has_column(REPORTS_TABLE, "texture_hash").await?;
    let rounds_has_evidence = manager.has_column(ROUNDS_TABLE, "texture_hash").await?;

    if !reports_has_evidence || reports_sql.contains(REPORTS_TEXTURE_FK) {
        rebuild_sqlite_reports(manager, reports_has_evidence).await?;
    }
    if !rounds_has_evidence || rounds_sql.contains(ROUNDS_TEXTURE_FK) {
        rebuild_sqlite_rounds(manager, rounds_has_evidence).await?;
    }
    create_sqlite_indexes(manager).await?;
    let violations = manager
        .get_connection()
        .query_all_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "PRAGMA foreign_key_check",
        ))
        .await?;
    if !violations.is_empty() {
        return Err(DbErr::Migration(
            "moderation evidence migration would violate foreign keys".into(),
        ));
    }
    Ok(())
}

async fn sqlite_table_sql(manager: &SchemaManager<'_>, table: &str) -> Result<String, DbErr> {
    let row = manager
        .get_connection()
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            format!("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = '{table}'"),
        ))
        .await?
        .ok_or_else(|| DbErr::Migration(format!("missing table {table}")))?;
    row.try_get_by_index(0)
}

async fn rebuild_sqlite_reports(
    manager: &SchemaManager<'_>,
    has_evidence: bool,
) -> Result<(), DbErr> {
    let previous_sequence = sqlite_sequence_value(manager, REPORTS_TABLE).await?;
    let new_columns = [
        "id",
        "texture_id",
        "round_id",
        "texture_hash",
        "texture_owner_user_id",
        "texture_type",
        "texture_model",
        "texture_display_name",
        "reporter_user_id",
        "reason",
        "message",
        "status",
        "admin_note",
        "handled_by_user_id",
        "handled_at",
        "created_at",
        "updated_at",
    ];
    let select = if has_evidence {
        new_columns.join(", ")
    } else {
        "r.id, r.texture_id, r.round_id, \
         (SELECT b.hash FROM minecraft_textures t JOIN minecraft_texture_blobs b \
            ON b.id = t.blob_id WHERE t.id = r.texture_id), \
         (SELECT t.user_id FROM minecraft_textures t WHERE t.id = r.texture_id), \
         (SELECT t.texture_type FROM minecraft_textures t WHERE t.id = r.texture_id), \
         (SELECT t.texture_model FROM minecraft_textures t WHERE t.id = r.texture_id), \
         (SELECT w.display_name FROM wardrobe_items w WHERE w.texture_id = r.texture_id), \
         r.reporter_user_id, r.reason, r.message, r.status, r.admin_note, \
         r.handled_by_user_id, r.handled_at, r.created_at, r.updated_at"
            .to_owned()
    };
    let statements = [
        format!(
            "CREATE TABLE \"{REPORTS_TABLE}_new\" (\
             \"id\" integer NOT NULL PRIMARY KEY AUTOINCREMENT, \
             \"texture_id\" integer NOT NULL, \
             \"round_id\" integer NULL, \
             \"texture_hash\" varchar(128) NOT NULL, \
             \"texture_owner_user_id\" bigint NOT NULL, \
             \"texture_type\" varchar(16) NOT NULL, \
             \"texture_model\" varchar(16) NOT NULL, \
             \"texture_display_name\" varchar(96) NULL, \
             \"reporter_user_id\" integer NOT NULL, \
             \"reason\" varchar(24) NOT NULL, \
             \"message\" text NULL, \
             \"status\" varchar(24) NOT NULL DEFAULT 'pending', \
             \"admin_note\" text NULL, \
             \"handled_by_user_id\" integer NULL, \
             \"handled_at\" timestamp_with_timezone_text NULL, \
             \"created_at\" timestamp_with_timezone_text NOT NULL, \
             \"updated_at\" timestamp_with_timezone_text NOT NULL, \
             FOREIGN KEY (\"reporter_user_id\") REFERENCES \"account_profiles\" (\"id\") ON DELETE CASCADE, \
             FOREIGN KEY (\"handled_by_user_id\") REFERENCES \"account_profiles\" (\"id\") ON DELETE SET NULL)"
        ),
        format!(
            "INSERT INTO \"{REPORTS_TABLE}_new\" ({}) SELECT {select} FROM \"{REPORTS_TABLE}\" r",
            new_columns.join(", ")
        ),
        format!("DROP TABLE \"{REPORTS_TABLE}\""),
        format!("ALTER TABLE \"{REPORTS_TABLE}_new\" RENAME TO \"{REPORTS_TABLE}\""),
    ];
    execute_sqlite_statements(manager, &statements).await?;
    restore_sqlite_sequence(manager, REPORTS_TABLE, previous_sequence).await
}

async fn rebuild_sqlite_rounds(
    manager: &SchemaManager<'_>,
    has_evidence: bool,
) -> Result<(), DbErr> {
    let previous_sequence = sqlite_sequence_value(manager, ROUNDS_TABLE).await?;
    let new_columns = [
        "id",
        "texture_id",
        "texture_hash",
        "texture_owner_user_id",
        "texture_type",
        "texture_model",
        "texture_display_name",
        "origin",
        "round_no",
        "status",
        "submitted_at",
        "reviewed_at",
        "reviewer_user_id",
        "review_note",
        "created_at",
        "updated_at",
    ];
    let select = if has_evidence {
        new_columns.join(", ")
    } else {
        "r.id, r.texture_id, \
         (SELECT b.hash FROM minecraft_textures t JOIN minecraft_texture_blobs b \
            ON b.id = t.blob_id WHERE t.id = r.texture_id), \
         (SELECT t.user_id FROM minecraft_textures t WHERE t.id = r.texture_id), \
         (SELECT t.texture_type FROM minecraft_textures t WHERE t.id = r.texture_id), \
         (SELECT t.texture_model FROM minecraft_textures t WHERE t.id = r.texture_id), \
         (SELECT w.display_name FROM wardrobe_items w WHERE w.texture_id = r.texture_id), \
         r.origin, r.round_no, r.status, r.submitted_at, r.reviewed_at, \
         r.reviewer_user_id, r.review_note, r.created_at, r.updated_at"
            .to_owned()
    };
    let statements = [
        format!(
            "CREATE TABLE \"{ROUNDS_TABLE}_new\" (\
             \"id\" integer NOT NULL PRIMARY KEY AUTOINCREMENT, \
             \"texture_id\" integer NOT NULL, \
             \"texture_hash\" varchar(128) NOT NULL, \
             \"texture_owner_user_id\" bigint NOT NULL, \
             \"texture_type\" varchar(16) NOT NULL, \
             \"texture_model\" varchar(16) NOT NULL, \
             \"texture_display_name\" varchar(96) NULL, \
             \"origin\" varchar(24) NOT NULL, \
             \"round_no\" integer NOT NULL DEFAULT 1, \
             \"status\" varchar(16) NOT NULL, \
             \"submitted_at\" timestamp_with_timezone_text NULL, \
             \"reviewed_at\" timestamp_with_timezone_text NULL, \
             \"reviewer_user_id\" bigint NULL, \
             \"review_note\" text NULL, \
             \"created_at\" timestamp_with_timezone_text NOT NULL, \
             \"updated_at\" timestamp_with_timezone_text NOT NULL)"
        ),
        format!(
            "INSERT INTO \"{ROUNDS_TABLE}_new\" ({}) SELECT {select} FROM \"{ROUNDS_TABLE}\" r",
            new_columns.join(", ")
        ),
        format!("DROP TABLE \"{ROUNDS_TABLE}\""),
        format!("ALTER TABLE \"{ROUNDS_TABLE}_new\" RENAME TO \"{ROUNDS_TABLE}\""),
    ];
    execute_sqlite_statements(manager, &statements).await?;
    restore_sqlite_sequence(manager, ROUNDS_TABLE, previous_sequence).await
}

/// Reads SQLite's AUTOINCREMENT high-water mark for `table`, if the table
/// has ever had a row inserted (or a sequence row still exists).
async fn sqlite_sequence_value(
    manager: &SchemaManager<'_>,
    table: &str,
) -> Result<Option<i64>, DbErr> {
    let connection = manager.get_connection();
    let exists = connection
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_sequence'"
                .to_owned(),
        ))
        .await?
        .ok_or_else(|| DbErr::Migration("sqlite_sequence probe returned no row".into()))?;
    let count: i64 = exists.try_get_by_index(0)?;
    if count == 0 {
        return Ok(None);
    }
    let row = connection
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            format!("SELECT seq FROM sqlite_sequence WHERE name = '{table}'"),
        ))
        .await?;
    row.map(|row| row.try_get_by_index(0)).transpose()
}

/// Restores the old AUTOINCREMENT high-water mark after a table rebuild:
/// dropping the old table discards its `sqlite_sequence` row, and copying
/// the remaining rows alone would let previously deleted ids be reused.
async fn restore_sqlite_sequence(
    manager: &SchemaManager<'_>,
    table: &str,
    previous: Option<i64>,
) -> Result<(), DbErr> {
    let Some(previous) = previous else {
        return Ok(());
    };
    let update = format!(
        "UPDATE sqlite_sequence SET seq = CASE WHEN seq < {previous} THEN {previous} ELSE seq END          WHERE name = '{table}'"
    );
    let insert = format!(
        "INSERT INTO sqlite_sequence (name, seq) SELECT '{table}', {previous}          WHERE NOT EXISTS (SELECT 1 FROM sqlite_sequence WHERE name = '{table}')"
    );
    execute_sqlite_statements(manager, &[update, insert]).await
}

async fn execute_sqlite_statements(
    manager: &SchemaManager<'_>,
    statements: &[String],
) -> Result<(), DbErr> {
    for statement in statements {
        manager
            .get_connection()
            .execute_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                statement.clone(),
            ))
            .await?;
    }
    Ok(())
}

async fn create_sqlite_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let statements = [
        "CREATE INDEX IF NOT EXISTS \"idx_texture_reports_status_created\" \
         ON \"minecraft_texture_reports\" (\"status\", \"created_at\", \"id\")",
        "CREATE INDEX IF NOT EXISTS \"idx_texture_reports_texture_status\" \
         ON \"minecraft_texture_reports\" (\"texture_id\", \"status\")",
        "CREATE INDEX IF NOT EXISTS \"idx_texture_reports_reporter_status\" \
         ON \"minecraft_texture_reports\" (\"reporter_user_id\", \"status\")",
        "CREATE INDEX IF NOT EXISTS \"idx_minecraft_texture_reports_status_created_id\" \
         ON \"minecraft_texture_reports\" (\"status\", \"created_at\", \"id\")",
        "CREATE INDEX IF NOT EXISTS \"idx_minecraft_texture_reports_texture_created_id\" \
         ON \"minecraft_texture_reports\" (\"texture_id\", \"created_at\", \"id\")",
        "CREATE INDEX IF NOT EXISTS \"idx_minecraft_texture_reports_content_status\" \
         ON \"minecraft_texture_reports\" \
            (\"texture_owner_user_id\", \"texture_hash\", \"status\")",
        "CREATE INDEX IF NOT EXISTS \"idx_texture_library_rounds_status\" \
         ON \"texture_library_rounds\" (\"status\", \"texture_id\")",
    ];
    execute_sqlite_statements(manager, &statements.map(str::to_owned)).await
}

#[cfg(test)]
mod tests;
