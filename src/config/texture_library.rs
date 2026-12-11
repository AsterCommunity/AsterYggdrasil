//! Runtime public texture library settings.

use aster_forge_config::system::{ConfigReadError, SyncConfigSnapshot};
use aster_forge_utils::setting::Switch;

use crate::config::definitions::{CONFIG_CATEGORY_TEXTURE_LIBRARY, Product};

aster_forge_config::define_config_group! {
    /// The public texture library settings.
    pub group TextureLibrary: ConfigGroup<Product>;
    /// Enable the public texture library and related user submission controls.
    pub const TEXTURE_LIBRARY_ENABLED: Switch = ("texture_library_enabled", || Switch::from(true))
        .i18n("settings_item_texture_library_enabled_label", "settings_item_texture_library_enabled_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_LIBRARY)
        .described("Enable the public texture library and related user submission controls");
    /// Require administrator review before submitted wardrobe textures are published to the public library.
    pub const TEXTURE_LIBRARY_REVIEW_REQUIRED: Switch = ("texture_library_review_required", || Switch::from(true))
        .i18n("settings_item_texture_library_review_required_label", "settings_item_texture_library_review_required_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_LIBRARY)
        .described("Require administrator review before submitted wardrobe textures are published to the public library");
}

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
