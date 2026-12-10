//! Runtime public texture library settings.

use aster_forge_config::system::{ConfigReadError, SyncConfigSnapshot};

use crate::config::definitions::{
    Product, TEXTURE_LIBRARY_ENABLED, TEXTURE_LIBRARY_REVIEW_REQUIRED,
};

/// Whether the public texture library is open and whether submissions wait for review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeTextureLibraryPolicy {
    /// Whether the public texture library is open.
    pub enabled: bool,
    /// Whether a texture submitted to the library waits for an admin's review.
    pub review_required: bool,
}

impl RuntimeTextureLibraryPolicy {
    /// The policy the stored settings give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        Ok(Self {
            enabled: TEXTURE_LIBRARY_ENABLED.read(values)?.get(),
            review_required: TEXTURE_LIBRARY_REVIEW_REQUIRED.read(values)?.get(),
        })
    }
}
