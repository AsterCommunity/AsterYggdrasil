//! End-to-end database migration tests against the shipped CLI binary, split by related
//! group under `database_migration_cli/`.

#![cfg(feature = "operations-cli")]

#[macro_use]
mod common;

mod database_migration_cli;
