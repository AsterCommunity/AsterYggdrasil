//! Shared domain types.
//!
//! Concrete submodules make type ownership explicit. Callers import domain
//! types from their owning modules, while shared infrastructure types come
//! directly from the owning Forge crates.

pub mod audit;
pub mod audit_log;
pub mod auth;
pub mod external_auth;
pub mod locale;
pub mod mail;
pub mod passkey;
pub mod permission;
pub mod permission_localization;
pub mod task;
pub mod user;
pub mod yggdrasil;
