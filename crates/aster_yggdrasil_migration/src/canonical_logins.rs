//! The stored usernames and email addresses the Forge adoption makes canonical, declared once for
//! the preflight that checks them (`m20261128_000001_require_canonical_logins`) and the migration
//! that rewrites them (`m20261209_000002_canonical_logins`), so the two cannot disagree.
//!
//! - `users.username` (unique) under the username policy: trimmed, checked, ASCII-lowercased;
//! - `users.email` (unique), `users.pending_email` and `user_invitations.email` as addresses:
//!   trimmed, NFC-composed, ASCII-lowercased, the domain UTS46-mapped. `pending_email` loses its
//!   unique index in `m20261209_000001_confirmed_email_ownership`, and an invitation's address
//!   may repeat, so equal canonical values are fine there.

use aster_forge_auth::migrations::{
    CanonicalColumns, CanonicalColumnsError, CanonicalForm, CanonicalTable,
};
use aster_forge_validation::username::UsernamePolicy;
use sea_orm_migration::prelude::DbErr;

/// The username policy the product's `USERNAME_POLICY` names, frozen here with the migrations.
const USERNAME_POLICY: UsernamePolicy = UsernamePolicy::ASCII_4_TO_16;

/// How the operator fixes the rows a refusal lists, appended to Forge's report. The SQL works on
/// every backend; the old release still runs meanwhile only where the refused run was rolled
/// back (`SQLite` and `PostgreSQL`).
const FIX_LISTED_ROWS: &str = "\nFix every listed row, using its key as the id, then start the \
new release again (on SQLite and PostgreSQL the old release still runs, so Admin -> Users \
works too): \
UPDATE users SET username = '<new username>' WHERE id = <key>; \
(4 to 16 ASCII letters, digits, '_' and '-', unique ignoring letter case) \
UPDATE users SET email = '<address>' WHERE id = <key>; \
UPDATE users SET pending_email = NULL WHERE id = <key>; \
DELETE FROM user_invitations WHERE id = <key>; (or correct its email)";

/// The columns, tables and canonical forms both migrations use.
pub(crate) fn columns() -> CanonicalColumns {
    CanonicalColumns::new()
        .table(
            CanonicalTable::new("users", "id")
                .unique("username", CanonicalForm::Username(USERNAME_POLICY))
                .unique("email", CanonicalForm::Email)
                .column("pending_email", CanonicalForm::Email),
        )
        .table(CanonicalTable::new("user_invitations", "id").column("email", CanonicalForm::Email))
}

/// The migration error for `error`: Forge's report, and for a refusal how to fix the rows.
pub(crate) fn migration_error(error: CanonicalColumnsError) -> DbErr {
    let refused = matches!(error, CanonicalColumnsError::Refused { .. });
    match DbErr::from(error) {
        DbErr::Migration(report) if refused => {
            DbErr::Migration(format!("{report}{FIX_LISTED_ROWS}"))
        }
        other => other,
    }
}
