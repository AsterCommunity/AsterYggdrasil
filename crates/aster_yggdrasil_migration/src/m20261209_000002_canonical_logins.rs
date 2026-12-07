//! Stored usernames and email addresses take the canonical form Forge's parsers produce.
//!
//! Forge's `Username` and `NormalizedEmail` each hold one value, which the product stores, looks
//! accounts up by, keeps unique and keys the login failure backoff on; the credential verifier
//! compares the stored value byte for byte with that canonical key. `CanonicalColumns` brings
//! the stored values to that form:
//!
//! - `users.username` (unique) under the username policy: trimmed, checked, ASCII-lowercased;
//! - `users.email` (unique), `users.pending_email` and `user_invitations.email` as addresses:
//!   trimmed, NFC-composed, ASCII-lowercased, the domain UTS46-mapped. `pending_email` lost its
//!   unique index in `m20261209_000001_confirmed_email_ownership`, and an invitation's address
//!   may repeat, so equal canonical values are fine there.
//!
//! A value that does not parse or fit, or two accounts sharing a canonical username or address,
//! refuses the upgrade before any row changes, listing every such row; the operator corrects or
//! renames them and starts again. On `MySQL` the columns become byte-exact
//! (`utf8mb4_0900_bin`). Irreversible: the original spelling is not kept.

use aster_forge_auth::migrations::{CanonicalColumns, CanonicalForm, CanonicalTable};
use aster_forge_validation::username::UsernamePolicy;
use sea_orm_migration::prelude::*;

/// The username policy the product's `USERNAME_POLICY` names, frozen here with the migration.
const USERNAME_POLICY: UsernamePolicy = UsernamePolicy::ASCII_4_TO_16;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        CanonicalColumns::new()
            .table(
                CanonicalTable::new("users", "id")
                    .unique("username", CanonicalForm::Username(USERNAME_POLICY))
                    .unique("email", CanonicalForm::Email)
                    .column("pending_email", CanonicalForm::Email),
            )
            .table(
                CanonicalTable::new("user_invitations", "id").column("email", CanonicalForm::Email),
            )
            .run(manager)
            .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "canonical usernames and email addresses cannot be restored to their original \
             spelling"
                .to_owned(),
        ))
    }
}
