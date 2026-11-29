//! Shared CLI helpers.

#[cfg(feature = "operations-cli")]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "shared foundation for upcoming operator commands (#70)"
    )
)]
pub(in crate::cli) mod context;
#[cfg(feature = "operations-cli")]
pub(in crate::cli) mod database;
pub(in crate::cli) mod error;
pub(in crate::cli) mod help;
#[cfg(feature = "operations-cli")]
pub(in crate::cli) mod input;
#[cfg(feature = "operations-cli")]
pub(in crate::cli) mod output;
#[cfg(feature = "operations-cli")]
pub(in crate::cli) mod terminal;
