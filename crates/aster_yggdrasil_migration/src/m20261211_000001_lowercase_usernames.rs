//! Lowercases every legacy username in place, before Forge's account import copies them.
//!
//! From the adoption on a username is case-insensitive: Forge stores it ASCII-lowercased in a
//! byte-unique column (`aster_forge_auth_accounts.username`). This runs **before** the import
//! because the import canonicalizes names itself and, of two names that differ only in case,
//! names only the one with the higher id (and proposes a rename for it). The maintainers' rule is
//! stricter: every colliding name is listed and nothing is renamed. After the import the legacy
//! column is no longer the truth (the reshape drops it), so lowercasing it then would change
//! nothing that is read.
//!
//! 1. Usernames that collide once lowercased ([`UsernameCollisions`]) refuse the upgrade in the
//!    upgrade preflight ([`crate::upgrade_preflight`]), before anything changes; nothing is ever
//!    renamed automatically. This migration reads them again under its own transaction.
//! 2. In the same transaction every username is lowercased. On SQLite the `users_search_fts`
//!    update trigger keeps the search table in step.
//! 3. Last, `username` and `email` are made byte-exact on MySQL (`utf8mb4_0900_bin`, through
//!    Forge's `ByteExactColumns`, which reads the catalog first and skips a column that already
//!    is; a rerun is a no-op). SQLite and PostgreSQL compare bytes already.
//!
//! The upgrade needs every instance stopped: an old instance could write a mixed-case name
//! between the check and the import. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the adoption of Forge's account table; remove when the history is squashed
//! into a baseline that starts after the adoption (0.1.0).

use std::fmt;

use aster_forge_db::DbError;
use aster_forge_db::transaction::with_transaction;
use aster_forge_db_migration::{ByteExactColumns, RefusalReport, RefusedCheck};
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, QueryResult, Statement};

use crate::legacy_users::USERS;
use crate::upgrade_preflight::WITH_A_DATABASE_CLIENT;

const USERNAME: &str = "username";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !legacy_usernames_present(manager).await? {
            return Ok(());
        }
        with_transaction(manager.get_connection(), async |txn| {
            let rows = txn
                .query_all_raw(collisions_statement(txn.get_database_backend()))
                .await?;
            if let Some(refused) = UsernameCollisions::of(&rows)? {
                return Err(LowercaseError::Collisions(refused));
            }
            #[expect(clippy::disallowed_methods, reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)")]
            let lowercase = Query::update()
                .table(USERS)
                .value(USERNAME, Func::lower(Expr::col(USERNAME)))
                .to_owned();
            txn.execute(&lowercase).await?;
            Ok::<(), LowercaseError>(())
        })
        .await?;
        ByteExactColumns::new()
            .table(USERS, &["username", "email"])
            .prepare(manager)
            .await?
            .apply(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "lowercasing usernames is irreversible; restore a pre-upgrade backup".to_owned(),
        ))
    }
}

/// Accounts whose usernames are equal once lowercased.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CollisionGroup {
    /// The shared lowercase name.
    pub(crate) lowercase: String,
    /// Every account of the group, by id: `(id, stored username)`.
    pub(crate) accounts: Vec<(i64, String)>,
}

/// One group in words; names are quoted escaped, so a stored name cannot forge a line.
impl fmt::Display for CollisionGroup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}:", self.lowercase)?;
        for (index, (id, username)) in self.accounts.iter().enumerate() {
            let separator = if index == 0 { " " } else { ", " };
            write!(formatter, "{separator}account {id} {username:?}")?;
        }
        Ok(())
    }
}

/// Usernames that differ only in case: every group, by lowercase name, its accounts by id. Neither
/// `Display` nor `Debug` holds a username; the report lists them for the operator.
#[derive(thiserror::Error)]
#[error(
    "{} groups of usernames differ only in case; usernames are case-insensitive from this release on",
    .0.len()
)]
pub(crate) struct UsernameCollisions(Vec<CollisionGroup>);

impl UsernameCollisions {
    /// The groups in the rows [`collisions_statement`] read; `None` without one.
    pub(crate) fn of(rows: &[QueryResult]) -> Result<Option<Self>, DbErr> {
        let mut groups: Vec<CollisionGroup> = Vec::new();
        for row in rows {
            let lowercase: String = row.try_get_by_index(0)?;
            let account = (row.try_get_by_index::<i64>(1)?, row.try_get_by_index(2)?);
            match groups.last_mut() {
                Some(group) if group.lowercase == lowercase => group.accounts.push(account),
                _ => groups.push(CollisionGroup {
                    lowercase,
                    accounts: vec![account],
                }),
            }
        }
        Ok((!groups.is_empty()).then_some(Self(groups)))
    }
}

impl fmt::Debug for UsernameCollisions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UsernameCollisions")
            .field("groups", &self.0.len())
            .finish_non_exhaustive()
    }
}

impl RefusedCheck for UsernameCollisions {
    fn report(&self) -> RefusalReport {
        RefusalReport::new(format!(
            "{self}. Nothing is renamed automatically: rename every account of each group but \
             one, then start the upgrade again: \
             UPDATE users SET username = '<new name>' WHERE id = <id>; {WITH_A_DATABASE_CLIENT}"
        ))
        .list("  ", &self.0)
    }
}

/// Why lowercasing refused or failed. Nothing changed either way.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LowercaseError {
    /// Usernames differ only in case.
    #[error("{0}")]
    Collisions(UsernameCollisions),
    /// A statement failed; the transaction rolled back.
    #[error("lowercasing usernames failed in the database")]
    Database(#[from] DbError),
}

impl From<DbErr> for LowercaseError {
    fn from(error: DbErr) -> Self {
        Self::Database(DbError::from(error))
    }
}

/// A migration reports `DbErr`: a failed statement passes the driver's error through, a refusal
/// becomes `DbErr::Migration` with every group on its own line (the operator's startup detail).
impl From<LowercaseError> for DbErr {
    fn from(error: LowercaseError) -> Self {
        match error {
            LowercaseError::Database(
                DbError::Driver(driver) | DbError::CommitOutcomeUnknown(driver),
            ) => driver.into_driver(),
            LowercaseError::Collisions(refused) => Self::Migration(refused.report().into_string()),
            LowercaseError::Database(other) => Self::Migration(other.to_string()),
        }
    }
}

/// Whether the legacy `users` table still holds the usernames this migration lowercases: the
/// import's own marker is `password_hash`, without which the table was moved already.
pub(crate) async fn legacy_usernames_present(manager: &SchemaManager<'_>) -> Result<bool, DbErr> {
    Ok(manager.has_table(USERS).await? && manager.has_column(USERS, "password_hash").await?)
}

/// Reads `(lowercase name, id, stored username)` of every account whose username equals another's
/// once lowercased, by lowercase name, then id.
pub(crate) fn collisions_statement(backend: DatabaseBackend) -> Statement {
    const LOWERED: &str = "lowered";
    // A derived table: MySQL refuses the same grouping inside `IN (...)` under
    // `ONLY_FULL_GROUP_BY` (error 1055).
    let groups = Query::select()
        .expr_as(Func::lower(Expr::col(USERNAME)), LOWERED)
        .from(USERS)
        .group_by_col(LOWERED)
        .and_having(Func::count(Expr::col(Asterisk)).gt(1))
        .to_owned();
    backend.build(
        Query::select()
            .column(("g", LOWERED))
            .columns([("u", "id"), ("u", USERNAME)])
            .from_as(USERS, "u")
            .join_subquery(
                JoinType::InnerJoin,
                groups,
                "g",
                Expr::expr(Func::lower(Expr::col(("u", USERNAME)))).equals(("g", LOWERED)),
            )
            .order_by(("g", LOWERED), Order::Asc)
            .order_by(("u", "id"), Order::Asc),
    )
}
