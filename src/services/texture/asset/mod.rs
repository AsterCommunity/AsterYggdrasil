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
pub(super) mod metadata;
#[cfg(test)]
mod moderation_tests;
#[cfg(test)]
mod purged_account_tests;
pub(super) mod query;
#[cfg(test)]
mod tests;
