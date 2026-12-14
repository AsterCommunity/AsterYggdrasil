//! Tests of the account adoption migrations (`m20261211_*`): the legacy `users` lowercased,
//! imported into Forge's account table, its short-lived state discarded and the table reshaped
//! into `account_profiles`.
//!
//! The synthetic cases run on the backend `ASTER_TEST_DATABASE_BACKEND` names (`sqlite`, the
//! default, `postgres` or `mysql`). The seeded cases (`seeded`) run against the pre-adoption
//! databases and are ignored unless `scripts/check-seeded-adoption.sh` starts them.

mod collision;
mod database;
mod legacy;
mod restart;
mod search;
mod seeded;
mod sessions;
mod state;
mod upgrade;

/// The first adoption migration: a run stopped before it leaves the legacy shape.
const FIRST: &str = "m20261211_000001_lowercase_usernames";
/// The account import.
const IMPORT: &str = "m20261211_000002_import_accounts";
/// The discard of the short-lived auth state.
const DISCARD: &str = "m20261211_000003_discard_short_lived_auth_state";
/// The reshape, the last adoption migration.
const RESHAPE: &str = "m20261211_000004_reshape_users";
/// The session extras and the end of the legacy launcher tokens.
const SESSION_EXTRAS: &str = "m20261211_000005_session_extras";
