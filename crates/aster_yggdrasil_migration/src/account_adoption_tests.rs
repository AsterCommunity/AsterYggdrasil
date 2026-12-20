//! Tests of the account adoption migrations (`m20261211_*`): the legacy `users` lowercased,
//! imported into Forge's account table, its short-lived state discarded and the table reshaped
//! into `account_profiles`, the linked external identities imported into Forge's identity table
//! and the provider table reshaped with its client secrets staged for their seal.
//!
//! The synthetic cases run on the backend `ASTER_TEST_DATABASE_BACKEND` names (`sqlite`, the
//! default, `postgres` or `mysql`). The seeded cases (`seeded`) run against the pre-adoption
//! databases and are ignored unless `scripts/check-seeded-adoption.sh` starts them.

mod collision;
mod database;
mod external;

mod operator_scopes;
mod player_names;
mod restart;
mod search;
mod seeded;
mod sessions;
mod state;
mod upgrade;

/// The first adoption migration: a run stopped before it leaves the legacy shape.
const FIRST: &str = crate::adoption_fixture::FIRST_ADOPTION_MIGRATION;
/// The account import.
const IMPORT: &str = "m20261211_000002_import_accounts";
/// The discard of the short-lived auth state.
const DISCARD: &str = "m20261211_000003_discard_short_lived_auth_state";
/// The reshape of `users` into `account_profiles`.
const RESHAPE: &str = "m20261211_000004_reshape_users";
/// The session extras and the end of the legacy launcher tokens.
const SESSION_EXTRAS: &str = "m20261211_000005_session_extras";
/// The import of the linked external identities.
const IDENTITIES: &str = "m20261211_000006_import_external_identities";
/// The provider reshape.
const PROVIDERS: &str = "m20261211_000007_external_auth_provider_policy";
