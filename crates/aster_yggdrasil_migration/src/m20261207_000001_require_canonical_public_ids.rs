//! Refuses the Forge adoption while any account's public id is not a canonical UUID v4.
//!
//! From the Forge adoption on, tokens name accounts by `users.public_uuid`, and the new subject
//! accepts only a UUID v4 in its canonical form. This check runs before the irreversible Forge
//! table imports that follow it: a value that is not a lowercase 32-digit UUID v4 (the form the
//! server generates) fails the upgrade with the affected user ids while the database is still
//! the old release's. Nothing is regenerated: the id is the account's public identity. The
//! migration changes nothing; `down` is a no-op.
//!
//! TODO(1.0): an upgrade check for databases from before the Forge adoption; remove when the
//! migration history is squashed into a baseline that starts after the Forge adoption (planned for
//! 0.1.0).

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, StatementBuilder};

#[derive(DeriveMigrationName)]
pub struct Migration;

/// How many offending user ids the error lists.
const LISTED_USERS: usize = 20;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        refuse_non_canonical_public_ids(manager).await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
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
enum Users {
    Table,
    Id,
    PublicUuid,
}

#[cfg(test)]
mod tests;
