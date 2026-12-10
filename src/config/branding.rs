//! Branding runtime settings: the site title, description, favicon and wordmarks.

use aster_forge_config::system::{ConfigReadError, SyncConfigSnapshot};
use aster_forge_validation::display::{DisplayText, PublicAssetUrl, TextBounds};

use crate::config::definitions::{
    BRANDING_DESCRIPTION, BRANDING_FAVICON_URL, BRANDING_TITLE, BRANDING_WORDMARK_DARK_URL,
    BRANDING_WORDMARK_LIGHT_URL, Product,
};

/// Site title shown when `branding_title` is empty.
pub const DEFAULT_BRANDING_TITLE: &str = "AsterYggdrasil";
/// Site description shown when `branding_description` is empty or still
/// holds a legacy template placeholder value.
pub const DEFAULT_BRANDING_DESCRIPTION: &str =
    "Self-hosted Minecraft skin site and Yggdrasil authentication server.";
/// Favicon URL shown when `branding_favicon_url` is empty; points at the asset
/// bundled with the embedded frontend.
pub const DEFAULT_BRANDING_FAVICON_URL: &str = "/favicon.svg";

/// The site title: trimmed, at most 120 bytes, without control characters.
#[derive(Debug)]
pub enum BrandingTitleBounds {}

impl TextBounds for BrandingTitleBounds {
    const MAX_BYTES: usize = 120;
    const NAME: &'static str = "branding_title";
}

/// A value of [`BrandingTitleBounds`]; empty reads as [`DEFAULT_BRANDING_TITLE`].
pub type BrandingTitle = DisplayText<BrandingTitleBounds>;

/// The site description: trimmed, at most 300 bytes, without control characters.
#[derive(Debug)]
pub enum BrandingDescriptionBounds {}

impl TextBounds for BrandingDescriptionBounds {
    const MAX_BYTES: usize = 300;
    const NAME: &'static str = "branding_description";
}

/// A value of [`BrandingDescriptionBounds`]; empty reads as [`DEFAULT_BRANDING_DESCRIPTION`].
pub type BrandingDescription = DisplayText<BrandingDescriptionBounds>;

/// A branding asset (favicon, wordmark): a root-relative path or an absolute http(s) URL, at
/// most 2048 bytes, without whitespace.
#[derive(Debug)]
pub enum BrandingAssetUrlBounds {}

impl TextBounds for BrandingAssetUrlBounds {
    const MAX_BYTES: usize = 2048;
    const NAME: &'static str = "branding asset URL";
}

/// A value of [`BrandingAssetUrlBounds`].
pub type BrandingAssetUrl = PublicAssetUrl<BrandingAssetUrlBounds>;

/// The branding the frontend and the mails show, with the defaults in place of empty values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branding {
    /// The site title.
    pub title: String,
    /// The site description.
    pub description: String,
    /// The favicon URL.
    pub favicon_url: String,
    /// The dark-theme wordmark URL; empty means text-only branding.
    pub wordmark_dark_url: String,
    /// The light-theme wordmark URL; empty means text-only branding.
    pub wordmark_light_url: String,
}

impl Branding {
    /// The branding the stored settings give.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        let description = or_default(
            BRANDING_DESCRIPTION.read(values)?.as_str(),
            DEFAULT_BRANDING_DESCRIPTION,
        );
        Ok(Self {
            title: or_default(
                BRANDING_TITLE.read(values)?.as_str(),
                DEFAULT_BRANDING_TITLE,
            ),
            description: if is_legacy_template_description(&description) {
                DEFAULT_BRANDING_DESCRIPTION.to_owned()
            } else {
                description
            },
            favicon_url: or_default(
                BRANDING_FAVICON_URL.read(values)?.as_str(),
                DEFAULT_BRANDING_FAVICON_URL,
            ),
            wordmark_dark_url: BRANDING_WORDMARK_DARK_URL.read(values)?.as_str().to_owned(),
            wordmark_light_url: BRANDING_WORDMARK_LIGHT_URL
                .read(values)?
                .as_str()
                .to_owned(),
        })
    }
}

fn or_default(value: &str, default: &str) -> String {
    if value.is_empty() { default } else { value }.to_owned()
}

/// Descriptions the service template this project started from stored as its default.
fn is_legacy_template_description(value: &str) -> bool {
    matches!(
        value,
        "Reusable Aster service foundation"
            | "Reusable Rust and React service foundation"
            | "Reusable Rust + React service foundation for Aster projects"
    )
}

#[cfg(test)]
mod tests;
