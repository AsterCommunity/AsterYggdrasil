//! Logical texture assets and physical blob lifecycle.

#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod commit_outcome_tests;
pub(super) mod deletion;
pub(super) mod image;
#[cfg(test)]
mod lifecycle_tests;
pub(super) mod maintenance;
#[cfg(test)]
mod purged_account_tests;
pub(super) mod query;
#[cfg(test)]
mod tests;
