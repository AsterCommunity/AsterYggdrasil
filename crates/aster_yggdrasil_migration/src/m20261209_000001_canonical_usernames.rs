//! Usernames become case-insensitive and are stored in their canonical form.
//!
//! Forge's `Username` holds one value, trimmed and ASCII-lowercased, which the product stores,
//! looks accounts up by, keeps unique and keys the login failure backoff on; the credential
//! verifier compares the stored value byte for byte with that canonical key. This migration
//! brings stored usernames to that form, following the adoption steps `Username` documents:
//!
//! 1. Before any change, usernames that collide once lowercased are reported and the migration
//!    refuses to run. Nothing is renamed automatically: the operator renames all but one of
//!    each group, then starts again.
//! 2. Every username is lowercased. Usernames were always restricted to ASCII letters, digits,
//!    `_` and `-`, so `LOWER` folds exactly as Forge does.
//! 3. On `MySQL`, `users.username` (and its unique index) becomes byte-exact
//!    (`utf8mb4_0900_bin`), checked against the catalog first so a rerun changes nothing. The
//!    other backends already compare bytes.
//!
//! Irreversible: the original letter case is not kept.

// TODO(AF): replace with aster_forge_auth::migrations::canonicalize_usernames

use aster_forge_db::ExecuteSql;
use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
use sea_orm_migration::prelude::*;

/// Colliding groups listed in the refusal; the count names the rest.
const REPORTED_COLLISIONS: usize = 20;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        refuse_colliding_usernames(db).await?;
        db.execute_sql("UPDATE users SET username = LOWER(username)")
            .await?;
        if manager.get_database_backend() == DatabaseBackend::MySql {
            make_mysql_username_byte_exact(manager).await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "lowercased usernames cannot be restored to their original case".to_owned(),
        ))
    }
}

/// Refuses to continue while two accounts share a username once lowercased.
async fn refuse_colliding_usernames(db: &impl ConnectionTrait) -> Result<(), DbErr> {
    let rows = db
        .query_all_raw(Statement::from_string(
            db.get_database_backend(),
            "SELECT LOWER(username) AS folded, COUNT(*) AS accounts FROM users \
             GROUP BY LOWER(username) HAVING COUNT(*) > 1 ORDER BY folded",
        ))
        .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut listed = Vec::with_capacity(rows.len().min(REPORTED_COLLISIONS));
    for row in rows.iter().take(REPORTED_COLLISIONS) {
        let folded: String = row.try_get("", "folded")?;
        let accounts: i64 = row.try_get("", "accounts")?;
        listed.push(format!("{folded} ({accounts} accounts)"));
    }
    let more = rows.len().saturating_sub(REPORTED_COLLISIONS);
    let more = if more == 0 {
        String::new()
    } else {
        format!(" and {more} more")
    };
    Err(DbErr::Migration(format!(
        "usernames are now case-insensitive, and {} usernames collide once lowercased: {}{more}. \
         Rename all but one account of each group (for example with \
         `UPDATE users SET username = '<new name>' WHERE id = <id>`), then start again; \
         nothing was changed",
        rows.len(),
        listed.join(", "),
    )))
}

/// Gives `users.username` the byte-exact `utf8mb4_0900_bin` collation unless it already has it.
async fn make_mysql_username_byte_exact(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let db = manager.get_connection();
    let row = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::MySql,
            "SELECT COLLATION_NAME AS collation_name FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'users' \
             AND COLUMN_NAME = 'username'",
        ))
        .await?
        .ok_or_else(|| DbErr::Migration("users.username is missing".to_owned()))?;
    let collation: Option<String> = row.try_get("", "collation_name")?;
    if collation.as_deref() == Some("utf8mb4_0900_bin") {
        return Ok(());
    }
    manager
        .alter_table(
            Table::alter()
                .table(Users::Table)
                .modify_column(
                    aster_forge_db_migration::ddl::binary_key(
                        DatabaseBackend::MySql,
                        "username",
                        128,
                    )
                    .not_null(),
                )
                .to_owned(),
        )
        .await
}

#[derive(DeriveIden)]
enum Users {
    Table,
}
