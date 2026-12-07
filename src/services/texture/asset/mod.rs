//! Logical texture assets and physical blob lifecycle.

pub(super) mod deletion;
#[cfg(test)]
mod library_round_tests;
#[cfg(test)]
mod lifecycle_tests;
pub(super) mod maintenance;
pub(super) mod query;
#[cfg(test)]
mod tests;
