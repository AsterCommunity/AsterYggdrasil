//! Switches the token subject to the account's public id and ends every stored refresh session.
//!
//! Tokens are now issued with the account's `public_uuid` as their subject; every token issued
//! before carried the integer user id and is refused. The stored sessions were all issued with
//! that subject, so they are deleted instead of staying listed until they expire. Users sign in
//! again once.
//!
//! The new subject accepts only a UUID v4 in its canonical form, so every stored `public_uuid`
//! is checked first: a value that is not a lowercase 32-digit UUID v4 (the form the server
//! generates) fails the migration with the affected user ids, before anything changes. Nothing
//! is regenerated: the id is the account's public identity. Irreversible: the sessions are gone.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, StatementBuilder};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// How many offending user ids the error lists.
const LISTED_USERS: usize = 20;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        refuse_non_canonical_public_ids(manager).await?;
        manager
            .exec_stmt(Query::delete().from_table(AuthSessions::Table).to_owned())
            .await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "deleted refresh sessions cannot be restored".to_owned(),
        ))
    }
}

async fn refuse_non_canonical_public_ids(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let connection = manager.get_connection();
    let select = Query::select()
        .columns([Users::Id, Users::PublicUuid])
        .from(Users::Table)
        .order_by(Users::Id, Order::Asc)
        .to_owned();
    let rows = connection
        .query_all_raw(StatementBuilder::build(
            &select,
            &connection.get_database_backend(),
        ))
        .await?;
    let mut offending = Vec::new();
    for row in rows {
        let id: i64 = row.try_get_by_index(0)?;
        let public_uuid: String = row.try_get_by_index(1)?;
        if !is_canonical_v4(&public_uuid) {
            offending.push(id);
        }
    }
    if offending.is_empty() {
        return Ok(());
    }
    let listed = offending
        .iter()
        .take(LISTED_USERS)
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    Err(DbErr::Migration(format!(
        "{} user(s) have a users.public_uuid that is not a lowercase 32-digit UUID v4 \
         (user ids: {listed}{}); tokens now name accounts by it. Give each such account a new \
         UUID v4 in that form (for example `uuidgen | tr -d - | tr A-F a-f`), keeping it \
         unique, then start the server again",
        offending.len(),
        if offending.len() > LISTED_USERS {
            ", ..."
        } else {
            ""
        },
    )))
}

/// Whether `value` is a UUID v4 of the RFC 9562 variant written as the server generates it:
/// 32 lowercase hex digits without hyphens.
fn is_canonical_v4(value: &str) -> bool {
    uuid::Uuid::try_parse(value).is_ok_and(|uuid| {
        uuid.get_version() == Some(uuid::Version::Random)
            && uuid.get_variant() == uuid::Variant::RFC4122
            && uuid.simple().to_string() == value
    })
}

#[derive(DeriveIden)]
enum AuthSessions {
    Table,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
    PublicUuid,
}

#[cfg(test)]
mod tests;
