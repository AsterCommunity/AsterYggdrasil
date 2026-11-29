//! Extract wardrobe membership and library moderation into first-class
//! tables.
//!
//! `minecraft_textures` previously carried `is_wardrobe_item`, `display_name`,
//! and the five `library_*` columns, so "what is this texture" was a
//! combination of flags instead of data. This migration:
//!
//! 1. creates `wardrobe_items` (one row per collected texture) and
//!    `texture_library_rounds` (one row per review round; a texture has at
//!    most one active round — `pending_review` or `published` — and
//!    superseded rounds are kept as history),
//! 2. migrates existing rows — private textures that carry a review record
//!    become `withdrawn` rounds so moderation history survives,
//! 3. drops the seven absorbed columns and their indexes.
//!
//! Irreversible by design: rolling back would require re-folding wardrobe
//! membership and moderation history into the dropped columns. Restore from
//! a pre-migration backup instead.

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
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // A persistent stage marker distinguishes "backfill completed, even
        // with zero copied rows" from "not copied yet": target-table empti-
        // ness cannot (a database may legitimately hold no wardrobe items).
        create_stage_marker(manager).await?;
        create_wardrobe_items(manager).await?;
        create_texture_library_rounds(manager).await?;
        migrate_wardrobe_rows(manager).await?;
        migrate_library_rows(manager).await?;
        mark_backfill_done(manager).await?;
        drop_dropped_indexes(manager).await?;
        drop_dropped_columns(manager).await?;
        drop_stage_marker(manager).await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Deliberate no-op, AsterDrive style: wardrobe membership and
        // library moderation history cannot be re-folded into the dropped
        // columns without data loss, and an Err here would permanently
        // wedge the whole downgrade chain for every later migration.
        // Rolling back past this migration requires restoring from a
        // pre-migration backup.
        Ok(())
    }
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

async fn drop_stage_marker(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .drop_table(Table::drop().table(M20261129Stage::Table).to_owned())
        .await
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
            "SELECT backfill_done FROM m20261129_stage".to_string(),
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
