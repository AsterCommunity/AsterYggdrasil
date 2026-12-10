//! Extract texture blobs, wardrobe membership, and library moderation into first-class
//! tables.
//!
//! `minecraft_textures` previously carried `is_wardrobe_item`, `display_name`,
//! and the five `library_*` columns, so "what is this texture" was a
//! combination of flags instead of data. This migration:
//!
//! 1. creates `minecraft_texture_blobs`, `wardrobe_items` (one row per collected texture) and
//!    `texture_library_rounds` (one row per review round; a texture has at
//!    most one active round — `pending_review` or `published` — and
//!    superseded rounds are kept as history),
//! 2. migrates existing rows — private textures that carry a review record
//!    become `withdrawn` rounds so moderation history survives,
//! 3. moves texture object metadata into blobs, then drops absorbed columns and indexes.
//!
//! Irreversible by design: rolling back would require re-folding wardrobe
//! membership and moderation history into the dropped columns. Restore from
//! a pre-migration backup instead.

use aster_forge_db::ExecuteSql;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, Statement};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Composite indexes on the absorbed columns.
const DROPPED_INDEXES: &[&str] = &[
    "idx_minecraft_textures_library_public",
    "idx_minecraft_textures_library_review_queue",
    "idx_minecraft_textures_library_status",
    "idx_minecraft_textures_user_library_status",
    "idx_minecraft_textures_user_wardrobe_updated",
    "idx_minecraft_textures_wardrobe_updated",
    "idx_minecraft_textures_public_library_updated",
    "idx_minecraft_textures_hash",
    "idx_minecraft_textures_storage_key",
];

/// Columns absorbed by the two new tables (order matters: SQLite can only
/// drop one column per statement).
const DROPPED_COLUMNS: &[&str] = &[
    "is_wardrobe_item",
    "display_name",
    "library_status",
    "library_submitted_at",
    "library_reviewed_at",
    "library_reviewer_user_id",
    "library_review_note",
    "hash",
    "storage_key",
    "mime_type",
    "file_size",
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // A persistent stage marker distinguishes "backfill completed, even
        // with zero copied rows" from "not copied yet": target-table empti-
        // ness cannot (a database may legitimately hold no wardrobe items).
        create_stage_marker(manager).await?;
        let backfilled = db_has_stage_marker(manager).await?;
        create_texture_blobs(manager).await?;
        add_texture_blob_id(manager).await?;
        create_wardrobe_items(manager).await?;
        create_texture_library_rounds(manager).await?;
        if !backfilled {
            migrate_texture_blobs(manager).await?;
            migrate_wardrobe_rows(manager).await?;
            migrate_library_rows(manager).await?;
            migrate_report_rounds(manager).await?;
            mark_backfill_done(manager).await?;
        }
        drop_dropped_indexes(manager).await?;
        if manager.get_database_backend() == DatabaseBackend::Sqlite {
            rebuild_sqlite_textures(manager).await?;
        } else {
            drop_dropped_columns(manager).await?;
            finish_blob_foreign_key(manager).await?;
        }
        create_asset_indexes(manager).await?;
        Ok(())
    }

    fn use_transaction(&self) -> Option<bool> {
        // SQLite must disable FK enforcement outside its local rebuild transaction.
        None
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "texture assets/blob migration is irreversible; restore a pre-migration backup"
                .to_owned(),
        ))
    }
}

#[derive(DeriveIden)]
enum MinecraftTextureBlobs {
    Table,
    Id,
    Hash,
    ActiveHash,
    StorageKey,
    MimeType,
    FileSize,
    RefCount,
    State,
    CleanupPendingSince,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum WardrobeItems {
    Table,
    Id,
    UserId,
    TextureId,
    DisplayName,
    CreatedAt,
}

#[derive(DeriveIden)]
enum TextureLibraryRounds {
    Table,
    Id,
    TextureId,
    Origin,
    Status,
    RoundNo,
    SubmittedAt,
    ReviewedAt,
    ReviewerUserId,
    ReviewNote,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum MinecraftTextures {
    Table,
    Id,
    BlobId,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

fn big_integer_pk<T: IntoIden>(column: T) -> ColumnDef {
    let mut column = ColumnDef::new(column);
    column
        .big_integer()
        .not_null()
        .auto_increment()
        .primary_key();
    column
}

fn utc_timestamp<T: IntoIden>(manager: &SchemaManager<'_>, column: T) -> ColumnDef {
    crate::time::utc_date_time_column(manager, column)
}

async fn create_texture_blobs(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(MinecraftTextureBlobs::Table)
                .if_not_exists()
                .col(big_integer_pk(MinecraftTextureBlobs::Id))
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::Hash)
                        .string_len(128)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::ActiveHash)
                        .string_len(128)
                        .null(),
                )
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::StorageKey)
                        .string_len(512)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::MimeType)
                        .string_len(64)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::FileSize)
                        .big_integer()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::RefCount)
                        .integer()
                        .not_null()
                        .default(0),
                )
                .col(
                    ColumnDef::new(MinecraftTextureBlobs::State)
                        .string_len(24)
                        .not_null()
                        .default("active"),
                )
                .col(
                    utc_timestamp(manager, MinecraftTextureBlobs::CleanupPendingSince)
                        .null()
                        .to_owned(),
                )
                .col(
                    utc_timestamp(manager, MinecraftTextureBlobs::CreatedAt)
                        .not_null()
                        .to_owned(),
                )
                .col(
                    utc_timestamp(manager, MinecraftTextureBlobs::UpdatedAt)
                        .not_null()
                        .to_owned(),
                )
                .to_owned(),
        )
        .await?;
    if manager
        .has_index(
            "minecraft_texture_blobs",
            "idx_texture_blobs_active_hash_unique",
        )
        .await?
    {
        return Ok(());
    }
    manager
        .create_index(
            Index::create()
                .name("idx_texture_blobs_active_hash_unique")
                .table(MinecraftTextureBlobs::Table)
                .col(MinecraftTextureBlobs::ActiveHash)
                .unique()
                .if_not_exists()
                .to_owned(),
        )
        .await
}

async fn add_texture_blob_id(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if manager.has_column("minecraft_textures", "blob_id").await? {
        return Ok(());
    }
    manager
        .alter_table(
            Table::alter()
                .table(MinecraftTextures::Table)
                .add_column(
                    ColumnDef::new(MinecraftTextures::BlobId)
                        .big_integer()
                        .not_null()
                        .default(0),
                )
                .to_owned(),
        )
        .await
}

async fn migrate_texture_blobs(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    let conflicts = db.query_one_raw(Statement::from_string(backend,
        "SELECT COUNT(*) AS conflicts FROM (SELECT storage_key FROM minecraft_textures GROUP BY storage_key HAVING COUNT(DISTINCT hash) > 1 OR COUNT(DISTINCT mime_type) > 1 OR MIN(file_size) <> MAX(file_size)) c".to_owned())).await?.ok_or_else(|| DbErr::Migration("blob conflict query returned no row".into()))?;
    let conflicts: i64 = conflicts.try_get_by_index(0)?;
    if conflicts != 0 {
        return Err(DbErr::Migration(
            "conflicting metadata for a shared texture storage key; repair before migration".into(),
        ));
    }
    db.execute_raw(Statement::from_string(backend,
        "INSERT INTO minecraft_texture_blobs (hash, active_hash, storage_key, mime_type, file_size, ref_count, state, created_at, updated_at) SELECT t.hash, CASE WHEN t.storage_key = (SELECT MIN(x.storage_key) FROM minecraft_textures x WHERE x.hash = t.hash) THEN t.hash ELSE NULL END, t.storage_key, t.mime_type, t.file_size, COUNT(*), 'active', MIN(t.created_at), MAX(t.updated_at) FROM minecraft_textures t WHERE NOT EXISTS (SELECT 1 FROM minecraft_texture_blobs b WHERE b.storage_key = t.storage_key) GROUP BY t.hash, t.storage_key, t.mime_type, t.file_size".to_owned())).await?;
    db.execute_raw(Statement::from_string(backend,
        "UPDATE minecraft_textures SET blob_id = (SELECT b.id FROM minecraft_texture_blobs b WHERE b.storage_key = minecraft_textures.storage_key) WHERE blob_id = 0".to_owned())).await?;
    Ok(())
}

async fn migrate_report_rounds(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if !manager
        .has_column("minecraft_texture_reports", "round_id")
        .await?
    {
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new("minecraft_texture_reports"))
                    .add_column(ColumnDef::new(Alias::new("round_id")).big_integer().null())
                    .to_owned(),
            )
            .await?;
    }
    manager.get_connection().execute_raw(Statement::from_string(manager.get_database_backend(),
        "UPDATE minecraft_texture_reports SET round_id = (SELECT r.id FROM texture_library_rounds r WHERE r.texture_id = minecraft_texture_reports.texture_id AND (r.submitted_at IS NULL OR r.submitted_at <= minecraft_texture_reports.created_at)) WHERE round_id IS NULL".to_owned())).await?;
    Ok(())
}

async fn finish_blob_foreign_key(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    let sql = match backend {
        DatabaseBackend::MySql => {
            "SELECT COUNT(*) FROM information_schema.table_constraints WHERE constraint_schema = DATABASE() AND table_name = 'minecraft_textures' AND constraint_name = 'fk_minecraft_textures_blob'"
        }
        _ => {
            "SELECT COUNT(*)::bigint FROM information_schema.table_constraints WHERE constraint_schema = current_schema() AND table_name = 'minecraft_textures' AND constraint_name = 'fk_minecraft_textures_blob'"
        }
    };
    let row = db
        .query_one_raw(Statement::from_string(backend, sql.to_owned()))
        .await?
        .ok_or_else(|| DbErr::Migration("missing constraint count".into()))?;
    let count: i64 = row.try_get_by_index(0)?;
    if count == 0 {
        manager
            .create_foreign_key(
                ForeignKey::create()
                    .name("fk_minecraft_textures_blob")
                    .from(MinecraftTextures::Table, MinecraftTextures::BlobId)
                    .to(MinecraftTextureBlobs::Table, MinecraftTextureBlobs::Id)
                    // NO ACTION has a consistent catalog representation on
                    // all supported backends (MySQL aliases RESTRICT to it).
                    .on_delete(ForeignKeyAction::NoAction)
                    .to_owned(),
            )
            .await?;
    }
    manager
        .alter_table(
            Table::alter()
                .table(MinecraftTextures::Table)
                .modify_column(
                    ColumnDef::new(MinecraftTextures::BlobId)
                        .big_integer()
                        .not_null(),
                )
                .to_owned(),
        )
        .await?;
    Ok(())
}

async fn rebuild_sqlite_textures(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if !manager.has_column("minecraft_textures", "hash").await? {
        return Ok(());
    }
    let statements = [
        "CREATE TABLE minecraft_textures_new (id INTEGER PRIMARY KEY AUTOINCREMENT, user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE, blob_id BIGINT NOT NULL REFERENCES minecraft_texture_blobs(id) ON DELETE NO ACTION, texture_type VARCHAR(16) NOT NULL, texture_model VARCHAR(16) NOT NULL DEFAULT 'default', width INTEGER NOT NULL, height INTEGER NOT NULL, visibility VARCHAR(16) NOT NULL DEFAULT 'private', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        "INSERT INTO minecraft_textures_new (id, user_id, blob_id, texture_type, texture_model, width, height, visibility, created_at, updated_at) SELECT id, user_id, blob_id, texture_type, texture_model, width, height, visibility, created_at, updated_at FROM minecraft_textures",
        "DROP TABLE minecraft_textures",
        "ALTER TABLE minecraft_textures_new RENAME TO minecraft_textures",
        "CREATE INDEX idx_minecraft_textures_user_type ON minecraft_textures(user_id, texture_type)",
    ];
    let sea_orm_migration::sea_orm::DatabaseExecutor::Connection(db) = manager.get_connection()
    else {
        // Product Migrator disables foreign keys before Forge's enclosing
        // migration-lock transaction. Reuse it instead of opening another.
        let connection = manager.get_connection();
        let row = connection
            .query_one_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                "PRAGMA foreign_keys",
            ))
            .await?
            .ok_or_else(|| DbErr::Migration("missing SQLite foreign-key mode".into()))?;
        if row.try_get_by_index::<i64>(0)? != 0 {
            return Err(DbErr::Migration("SQLite texture rebuild requires foreign keys disabled before its outer transaction".into()));
        }
        for sql in statements {
            connection.execute_sql(sql).await?;
        }
        let violations = connection
            .query_all_raw(Statement::from_string(
                DatabaseBackend::Sqlite,
                "PRAGMA foreign_key_check",
            ))
            .await?;
        if !violations.is_empty() {
            return Err(DbErr::Migration(
                "texture rebuild would violate foreign keys".into(),
            ));
        }
        return Ok(());
    };
    // Direct schema/CLI calls pin one connection for PRAGMA, rebuild and restore.
    let connection = db
        .get_sqlite_connection_pool()
        .acquire()
        .await
        .map_err(|e| DbErr::Migration(e.to_string()))?;
    struct RebuildConnection {
        connection: sea_orm_migration::sea_orm::sqlx::pool::PoolConnection<
            sea_orm_migration::sea_orm::sqlx::Sqlite,
        >,
        dirty: bool,
    }
    impl Drop for RebuildConnection {
        fn drop(&mut self) {
            // Cancellation must not return a connection with FK checks off
            // or a half-open transaction to the application pool.
            if self.dirty {
                self.connection.close_on_drop();
            }
        }
    }
    let mut guard = RebuildConnection {
        connection,
        dirty: true,
    };
    use sea_orm_migration::sea_orm::sqlx::{Executor, Row};
    let original_mode: i64 = sea_orm_migration::sea_orm::sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&mut *guard.connection)
        .await
        .map_err(|e| DbErr::Migration(e.to_string()))?;
    let result = async {
        let conn = &mut *guard.connection;
        conn.execute("PRAGMA foreign_keys=OFF").await?;
        conn.execute("BEGIN IMMEDIATE").await?;
        for sql in statements {
            conn.execute(sql).await?;
        }
        let violations = sea_orm_migration::sea_orm::sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&mut *conn)
            .await?;
        if !violations.is_empty() {
            return Err(sea_orm_migration::sea_orm::sqlx::Error::Protocol(format!(
                "texture migration foreign key violation in {}",
                violations[0].get::<String, _>(0)
            )));
        }
        conn.execute("COMMIT").await?;
        Ok::<_, sea_orm_migration::sea_orm::sqlx::Error>(())
    }
    .await;
    if result.is_err()
        && let Err(error) = (&mut *guard.connection).execute("ROLLBACK").await
    {
        return Err(DbErr::Migration(format!(
            "SQLite rebuild failed and rollback failed: {error}"
        )));
    }
    (&mut *guard.connection)
        .execute(if original_mode != 0 {
            "PRAGMA foreign_keys=ON"
        } else {
            "PRAGMA foreign_keys=OFF"
        })
        .await
        .map_err(|error| DbErr::Migration(error.to_string()))?;
    guard.dirty = false;
    result.map_err(|error| DbErr::Migration(error.to_string()))
}

async fn create_asset_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for (name, columns) in [
        ("idx_texture_assets_blob", vec!["blob_id"]),
        (
            "idx_texture_assets_user_updated",
            vec!["user_id", "updated_at", "id"],
        ),
        ("idx_texture_assets_updated", vec!["updated_at", "id"]),
    ] {
        if !manager.has_index("minecraft_textures", name).await? {
            let mut index = Index::create();
            index.name(name).table(MinecraftTextures::Table);
            for column in columns {
                index.col(Alias::new(column));
            }
            manager.create_index(index.to_owned()).await?;
        }
    }
    Ok(())
}

async fn create_wardrobe_items(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(WardrobeItems::Table)
                .if_not_exists()
                .col(big_integer_pk(WardrobeItems::Id))
                .col(
                    ColumnDef::new(WardrobeItems::UserId)
                        .big_integer()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(WardrobeItems::TextureId)
                        .big_integer()
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(WardrobeItems::DisplayName).text().null())
                .col(
                    utc_timestamp(manager, WardrobeItems::CreatedAt)
                        .not_null()
                        .to_owned(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_wardrobe_items_user")
                        .from(WardrobeItems::Table, WardrobeItems::UserId)
                        .to(Users::Table, Users::Id),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_wardrobe_items_texture")
                        .from(WardrobeItems::Table, WardrobeItems::TextureId)
                        .to(MinecraftTextures::Table, MinecraftTextures::Id),
                )
                .to_owned(),
        )
        .await?;
    create_wardrobe_user_index(manager).await
}

async fn create_texture_library_rounds(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(TextureLibraryRounds::Table)
                .if_not_exists()
                .col(big_integer_pk(TextureLibraryRounds::Id))
                .col(
                    // Deliberately NOT unique: a texture accumulates one row
                    // per review round. The "at most one active round"
                    // invariant (status pending_review or published) is
                    // enforced by the submit path under the texture row
                    // lock — a cross-database partial unique index is not
                    // available on MySQL.
                    ColumnDef::new(TextureLibraryRounds::TextureId)
                        .big_integer()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(TextureLibraryRounds::Origin)
                        .string_len(24)
                        .not_null(),
                )
                .col(
                    ColumnDef::new(TextureLibraryRounds::RoundNo)
                        .big_integer()
                        .not_null()
                        .default(1),
                )
                .col(
                    ColumnDef::new(TextureLibraryRounds::Status)
                        .string_len(16)
                        .not_null(),
                )
                .col(
                    utc_timestamp(manager, TextureLibraryRounds::SubmittedAt)
                        .null()
                        .to_owned(),
                )
                .col(
                    utc_timestamp(manager, TextureLibraryRounds::ReviewedAt)
                        .null()
                        .to_owned(),
                )
                .col(
                    ColumnDef::new(TextureLibraryRounds::ReviewerUserId)
                        .big_integer()
                        .null(),
                )
                .col(
                    ColumnDef::new(TextureLibraryRounds::ReviewNote)
                        .text()
                        .null(),
                )
                .col(
                    utc_timestamp(manager, TextureLibraryRounds::CreatedAt)
                        .not_null()
                        .to_owned(),
                )
                .col(
                    utc_timestamp(manager, TextureLibraryRounds::UpdatedAt)
                        .not_null()
                        .to_owned(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_texture_library_rounds_texture")
                        .from(TextureLibraryRounds::Table, TextureLibraryRounds::TextureId)
                        .to(MinecraftTextures::Table, MinecraftTextures::Id),
                )
                .to_owned(),
        )
        .await?;
    create_round_status_index(manager).await
}

/// One-row marker recording that both backfill statements completed. Lives
/// only for the duration of this migration.
#[derive(DeriveIden)]
enum M20261129Stage {
    Table,
    BackfillDone,
}

async fn create_stage_marker(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(M20261129Stage::Table)
                .if_not_exists()
                .col(
                    ColumnDef::new(M20261129Stage::BackfillDone)
                        .boolean()
                        .not_null(),
                )
                .to_owned(),
        )
        .await
}

async fn mark_backfill_done(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    db.execute_raw(Statement::from_string(
        backend,
        "INSERT INTO m20261129_stage (backfill_done) VALUES (TRUE)".to_string(),
    ))
    .await?;
    Ok(())
}

/// Reads the stage marker (missing table = not marked).
async fn db_has_stage_marker(manager: &SchemaManager<'_>) -> Result<bool, DbErr> {
    if !manager.has_table("m20261129_stage").await? {
        return Ok(false);
    }
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    let row = db
        .query_one_raw(Statement::from_string(
            backend,
            "SELECT backfill_done FROM m20261129_stage WHERE backfill_done = TRUE".to_string(),
        ))
        .await?;
    let done: bool = row
        .and_then(|row| row.try_get_by_index(0).ok())
        .unwrap_or(false);
    Ok(done)
}

/// Whether `minecraft_textures` still carries `column`. The backfill stages
/// consult this so a resumed run (previous attempt died after the column
/// drop — MySQL DDL commits implicitly, so there is no enclosing transaction
/// to roll it back) skips the copy instead of failing on a missing source
/// column: an absent source column proves the copy already completed.
async fn minecraft_textures_has_column(
    manager: &SchemaManager<'_>,
    column: &str,
) -> Result<bool, DbErr> {
    // sea-orm consults the backend catalog with the correct schema
    // qualification on every database (a hand-rolled information_schema
    // query missed the schema filter on PostgreSQL).
    manager.has_column("minecraft_textures", column).await
}

/// Whether `index_name` already exists on `table_name` (MySQL only; the
/// other backends use `CREATE INDEX IF NOT EXISTS`, which MySQL lacks and
/// sea-query silently builds without). Keeps a resumed run past the index
/// creation from failing on `CREATE INDEX` for an index that already exists.
async fn mysql_index_exists(
    manager: &SchemaManager<'_>,
    table_name: &str,
    index_name: &str,
) -> Result<bool, DbErr> {
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    let row = db
        .query_one_raw(Statement::from_string(
            backend,
            format!(
                "SELECT COUNT(*) AS found FROM information_schema.statistics \
                 WHERE table_schema = DATABASE() AND table_name = '{table_name}' \
                 AND index_name = '{index_name}'"
            ),
        ))
        .await?;
    let found: i64 = row
        .and_then(|row| row.try_get_by_index(0).ok())
        .unwrap_or(0);
    Ok(found > 0)
}

/// Creates `idx_wardrobe_items_user_id` unless it already exists (MySQL
/// lacks `IF NOT EXISTS` for index creation).
async fn create_wardrobe_user_index(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if manager.get_database_backend() == DatabaseBackend::MySql
        && mysql_index_exists(manager, "wardrobe_items", "idx_wardrobe_items_user_id").await?
    {
        return Ok(());
    }
    manager
        .create_index(
            Index::create()
                .name("idx_wardrobe_items_user_id")
                .table(WardrobeItems::Table)
                .col(WardrobeItems::UserId)
                .if_not_exists()
                .to_owned(),
        )
        .await
}

/// Creates `idx_texture_library_rounds_status` unless it already exists
/// (MySQL lacks `IF NOT EXISTS` for index creation).
async fn create_round_status_index(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if manager.get_database_backend() == DatabaseBackend::MySql
        && mysql_index_exists(
            manager,
            "texture_library_rounds",
            "idx_texture_library_rounds_status",
        )
        .await?
    {
        return Ok(());
    }
    manager
        .create_index(
            Index::create()
                .name("idx_texture_library_rounds_status")
                .table(TextureLibraryRounds::Table)
                .col(TextureLibraryRounds::Status)
                .col(TextureLibraryRounds::TextureId)
                .if_not_exists()
                .to_owned(),
        )
        .await
}

/// Wardrobe rows: one per `is_wardrobe_item = true` texture. The bare
/// truthy comparison works on all three backends (SQLite integer, MySQL
/// tinyint, PostgreSQL boolean).
async fn migrate_wardrobe_rows(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if !minecraft_textures_has_column(manager, "is_wardrobe_item").await? {
        // The source column is gone: a previous attempt either completed
        // the backfill (the marker is written before any column drops
        // start) or interrupted in an unrecoverable window — the marker
        // tells them apart, so an empty-but-legitimate target never trips
        // a false failure.
        if !db_has_stage_marker(manager).await? {
            return Err(DbErr::Migration(
                "m20261129_000001 cannot resume: the source columns are \
                 dropped but the backfill marker is missing; restore from a \
                 pre-migration backup"
                    .to_string(),
            ));
        }
        return Ok(());
    }
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    db.execute_raw(Statement::from_string(
        backend,
        "INSERT INTO wardrobe_items (user_id, texture_id, display_name, created_at) \
         SELECT user_id, id, display_name, created_at \
         FROM minecraft_textures \
         WHERE is_wardrobe_item \
           AND id NOT IN (SELECT texture_id FROM wardrobe_items)",
    ))
    .await?;
    Ok(())
}

/// Library rows: non-private statuses map one-to-one; private textures with
/// a review record become `withdrawn` entries (they left the library after
/// participating), private textures without one never joined and get no row.
async fn migrate_library_rows(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if !minecraft_textures_has_column(manager, "library_status").await? {
        // See the wardrobe branch: the marker distinguishes a completed
        // backfill from an unrecoverable interruption.
        if !db_has_stage_marker(manager).await? {
            return Err(DbErr::Migration(
                "m20261129_000001 cannot resume: the source columns are \
                 dropped but the backfill marker is missing; restore from a \
                 pre-migration backup"
                    .to_string(),
            ));
        }
        return Ok(());
    }
    let db = manager.get_connection();
    let backend = manager.get_database_backend();
    // Backfilled rows are the texture's first round (round_no = 1). The
    // origin is derivable: `withdrawn` backfills record an administrative
    // departure (admin takedown or report disposition), everything else was
    // a user submission.
    db.execute_raw(Statement::from_string(
        backend,
        "INSERT INTO texture_library_rounds \
           (texture_id, origin, status, round_no, submitted_at, reviewed_at, reviewer_user_id, review_note, created_at, updated_at) \
         SELECT id, 'user_submission', library_status, 1, library_submitted_at, library_reviewed_at, \
                library_reviewer_user_id, library_review_note, created_at, updated_at \
         FROM minecraft_textures \
         WHERE library_status <> 'private' \
           AND id NOT IN (SELECT texture_id FROM texture_library_rounds)",
    ))
    .await?;
    db.execute_raw(Statement::from_string(
        backend,
        "INSERT INTO texture_library_rounds \
           (texture_id, origin, status, round_no, submitted_at, reviewed_at, reviewer_user_id, review_note, created_at, updated_at) \
         SELECT id, 'admin_takedown', 'withdrawn', 1, library_submitted_at, library_reviewed_at, \
                library_reviewer_user_id, library_review_note, created_at, updated_at \
         FROM minecraft_textures \
         WHERE library_status = 'private' AND library_reviewed_at IS NOT NULL \
           AND id NOT IN (SELECT texture_id FROM texture_library_rounds)",
    ))
    .await?;
    Ok(())
}

async fn drop_dropped_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    // Existence is checked *before* the DDL is issued, so no error message
    // ever has to be parsed (localized MySQL messages would defeat that).
    for name in DROPPED_INDEXES {
        if !manager.has_index("minecraft_textures", name).await? {
            continue;
        }
        aster_forge_db_migration::drop_index_if_exists(
            manager.get_connection(),
            "minecraft_textures",
            name,
        )
        .await?;
    }
    Ok(())
}

async fn drop_dropped_columns(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    // One column per statement: SQLite only supports single-column drops.
    // Each drop is guarded by a pre-check, so a retried run skips columns it
    // already dropped without parsing any (possibly localized) error text.
    for column in DROPPED_COLUMNS {
        if !minecraft_textures_has_column(manager, column).await? {
            continue;
        }
        manager
            .alter_table(
                Table::alter()
                    .table(MinecraftTextures::Table)
                    .drop_column(Alias::new(*column))
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}
