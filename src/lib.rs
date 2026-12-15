//! AsterYggdrasil backend crate.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::unreachable,
        clippy::expect_used,
        clippy::panic,
        clippy::unimplemented,
        clippy::todo
    )
)]

pub use aster_yggdrasil_model::{entities, types};

pub mod api;
pub mod cli;
pub mod components;
pub mod config;
pub mod db;
pub mod errors;
pub mod runtime;
pub mod services;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support;
pub mod texture_storage;
pub mod utils;
