//! The legacy `users` table as Forge's account import reads it: one description shared by the
//! import (`m20261211_000002_import_accounts`) and the reshape (`m20261211_000004_reshape_users`),
//! so both name the same table, policy and public id column.
//!
//! TODO(1.0): part of the adoption of Forge's account table; remove with the migrations that use
//! it when the history is squashed into a baseline that starts after the adoption (0.1.0).

use aster_forge_auth::accounts::import::{AccountImport, PublicIdSource};
use aster_forge_validation::identity::username::UsernamePolicy;

/// The legacy users table.
pub(crate) const USERS: &str = "users";

/// The account import of `users`:
///
/// - usernames parsed with the rule Yggdrasil has always applied (4 to 16 ASCII letters, digits,
///   `_` and `-`);
/// - public ids taken from `public_uuid` (the tokens' `sub` from the adoption on), never
///   generated;
/// - an account without a confirmed address that has a linked external identity becomes
///   `Unchecked` and loses its password hash;
/// - passkeys counted per unconfirmed account in the preflight report.
pub(crate) fn import() -> AccountImport {
    AccountImport::new(USERS, UsernamePolicy::ASCII_4_TO_16)
        .public_id(PublicIdSource::Column("public_uuid"))
        .linked_identities("external_auth_identities", "user_id")
        .listed_credentials("passkey", "passkeys", "user_id")
}
