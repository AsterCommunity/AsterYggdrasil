//! Runtime texture preview rendering settings.

use std::fmt;
use std::str::FromStr;

use aster_forge_config::ConfigValueProblem;
use aster_forge_config::system::{
    ConfigReadError, ConfigValueType, SettingValue, SyncConfigSnapshot,
    parse_single_string_enum_selection,
};
use aster_forge_utils::setting::{Bounded, Bounds, CountBounds, FiniteF32, Switch};
use aster_yggdrasil_render::{
    Skin2dPreviewOptions, SkinPreviewOptions, SkinPreviewProfile, TexturePreviewOptions,
};
use image::Rgba;
use serde::Serialize;

use crate::config::definitions::{CONFIG_CATEGORY_TEXTURE_PREVIEW, Product};
use crate::config::setting_error::{SettingValueError, SettingValueProblem};

aster_forge_config::define_config_group! {
    /// The texture preview rendering settings.
    pub group TexturePreview: ConfigGroup<Product>;
    /// Texture preview render engine: skin-3d or skin-2d.
    pub const TEXTURE_PREVIEW_ENGINE: TexturePreviewEngine = ("texture_preview_engine", || TexturePreviewEngine::Skin3d)
        .i18n("settings_item_texture_preview_engine_label", "settings_item_texture_preview_engine_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Texture preview render engine: skin-3d or skin-2d");
    /// 3D texture preview quality profile: fast, default, or quality.
    pub const TEXTURE_PREVIEW_PROFILE: TexturePreviewQualityProfile = ("texture_preview_profile", || TexturePreviewQualityProfile::Default)
        .i18n("settings_item_texture_preview_profile_label", "settings_item_texture_preview_profile_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview quality profile: fast, default, or quality");
    /// Rendered texture preview width in pixels.
    pub const TEXTURE_PREVIEW_WIDTH: PreviewPixels = ("texture_preview_width", PreviewPixels::new::<430>)
        .i18n("settings_item_texture_preview_width_label", "settings_item_texture_preview_width_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Rendered texture preview width in pixels");
    /// Rendered texture preview height in pixels.
    pub const TEXTURE_PREVIEW_HEIGHT: PreviewPixels = ("texture_preview_height", PreviewPixels::new::<430>)
        .i18n("settings_item_texture_preview_height_label", "settings_item_texture_preview_height_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Rendered texture preview height in pixels");
    /// Texture preview background: transparent, none, white, black, #RRGGBB, or #RRGGBBAA.
    pub const TEXTURE_PREVIEW_BACKGROUND: TexturePreviewBackground = ("texture_preview_background", TexturePreviewBackground::default)
        .i18n("settings_item_texture_preview_background_label", "settings_item_texture_preview_background_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Texture preview background: transparent, none, white, black, #RRGGBB, or #RRGGBBAA");
    /// Whether texture previews render skin second-layer regions.
    pub const TEXTURE_PREVIEW_SHOW_OUTER_LAYER: Switch = ("texture_preview_show_outer_layer", || Switch::from(true))
        .i18n("settings_item_texture_preview_show_outer_layer_label", "settings_item_texture_preview_show_outer_layer_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("Whether texture previews render skin second-layer regions");
    /// 3D texture preview orthographic scale.
    pub const TEXTURE_PREVIEW_3D_SCALE: FiniteF32 = ("texture_preview_3d_scale", || const { FiniteF32::constant(11.5) })
        .i18n("settings_item_texture_preview_3d_scale_label", "settings_item_texture_preview_3d_scale_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview orthographic scale");
    /// 3D texture preview camera pitch in degrees.
    pub const TEXTURE_PREVIEW_3D_PITCH: FiniteF32 = ("texture_preview_3d_pitch", || const { FiniteF32::constant(30.0) })
        .i18n("settings_item_texture_preview_3d_pitch_label", "settings_item_texture_preview_3d_pitch_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview camera pitch in degrees");
    /// 3D texture preview front view yaw in degrees.
    pub const TEXTURE_PREVIEW_3D_FRONT_YAW: FiniteF32 = ("texture_preview_3d_front_yaw", || const { FiniteF32::constant(-45.0) })
        .i18n("settings_item_texture_preview_3d_front_yaw_label", "settings_item_texture_preview_3d_front_yaw_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview front view yaw in degrees");
    /// 3D texture preview back view yaw in degrees.
    pub const TEXTURE_PREVIEW_3D_BACK_YAW: FiniteF32 = ("texture_preview_3d_back_yaw", || const { FiniteF32::constant(135.0) })
        .i18n("settings_item_texture_preview_3d_back_yaw_label", "settings_item_texture_preview_3d_back_yaw_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview back view yaw in degrees");
    /// 3D texture preview spacing between front and back views.
    pub const TEXTURE_PREVIEW_3D_SPACING: FiniteF32 = ("texture_preview_3d_spacing", || const { FiniteF32::constant(35.0) })
        .i18n("settings_item_texture_preview_3d_spacing_label", "settings_item_texture_preview_3d_spacing_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview spacing between front and back views");
    /// 3D texture preview horizontal offset in pixels.
    pub const TEXTURE_PREVIEW_3D_X_OFFSET: FiniteF32 = ("texture_preview_3d_x_offset", || const { FiniteF32::constant(0.0) })
        .i18n("settings_item_texture_preview_3d_x_offset_label", "settings_item_texture_preview_3d_x_offset_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview horizontal offset in pixels");
    /// 3D texture preview vertical offset in pixels.
    pub const TEXTURE_PREVIEW_3D_Y_OFFSET: FiniteF32 = ("texture_preview_3d_y_offset", || const { FiniteF32::constant(-24.0) })
        .i18n("settings_item_texture_preview_3d_y_offset_label", "settings_item_texture_preview_3d_y_offset_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview vertical offset in pixels");
    /// 3D texture preview vertical center anchor ratio.
    pub const TEXTURE_PREVIEW_3D_CENTER_Y: FiniteF32 = ("texture_preview_3d_center_y", || const { FiniteF32::constant(0.56) })
        .i18n("settings_item_texture_preview_3d_center_y_label", "settings_item_texture_preview_3d_center_y_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview vertical center anchor ratio");
    /// 3D texture preview supersampling factor from 1 to 4.
    pub const TEXTURE_PREVIEW_3D_SUPERSAMPLING: Supersampling = ("texture_preview_3d_supersampling", Supersampling::new::<2>)
        .i18n("settings_item_texture_preview_3d_supersampling_label", "settings_item_texture_preview_3d_supersampling_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("3D texture preview supersampling factor from 1 to 4");
    /// 2D texture preview padding in pixels.
    pub const TEXTURE_PREVIEW_2D_PADDING: PreviewPixels = ("texture_preview_2d_padding", PreviewPixels::new::<24>)
        .i18n("settings_item_texture_preview_2d_padding_label", "settings_item_texture_preview_2d_padding_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("2D texture preview padding in pixels");
    /// 2D texture preview spacing between front and back views.
    pub const TEXTURE_PREVIEW_2D_SPACING: PreviewPixels = ("texture_preview_2d_spacing", PreviewPixels::new::<35>)
        .i18n("settings_item_texture_preview_2d_spacing_label", "settings_item_texture_preview_2d_spacing_desc")
        .in_category(CONFIG_CATEGORY_TEXTURE_PREVIEW)
        .described("2D texture preview spacing between front and back views");
}

/// The supersampling factor the `default` profile stands for: a stored factor other than this
/// one overrides the profile's own.
pub const DEFAULT_TEXTURE_PREVIEW_3D_SUPERSAMPLING: u8 = 2;

/// A preview dimension, padding or spacing in pixels: 1 to `u32::MAX`.
#[derive(Debug)]
pub enum PreviewPixelsBounds {}

impl Bounds for PreviewPixelsBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 0xffff_ffff;
    const NAME: &'static str = "texture preview size (pixels)";
}

impl CountBounds for PreviewPixelsBounds {}

/// A value of [`PreviewPixelsBounds`].
pub type PreviewPixels = Bounded<PreviewPixelsBounds>;

/// The 3D renderer's supersampling factor: 1 to 4.
#[derive(Debug)]
pub enum SupersamplingBounds {}

impl Bounds for SupersamplingBounds {
    const MIN: u64 = 1;
    const MAX: u64 = 4;
    const NAME: &'static str = "texture preview supersampling";
}

impl CountBounds for SupersamplingBounds {}

/// A value of [`SupersamplingBounds`].
pub type Supersampling = Bounded<SupersamplingBounds>;

/// Server-side renderer used to draw texture previews.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TexturePreviewEngine {
    /// Isometric 3D render (front and back views).
    Skin3d,
    /// Flat 2D face layout.
    Skin2d,
}

impl TexturePreviewEngine {
    /// Every engine in canonical order, used for validation and schema docs.
    pub const ALL: [Self; 2] = [Self::Skin3d, Self::Skin2d];

    /// Kebab-case name as stored in the runtime config value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skin3d => "skin-3d",
            Self::Skin2d => "skin-2d",
        }
    }

    fn from_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "skin-3d" | "3d" => Some(Self::Skin3d),
            "skin-2d" | "2d" => Some(Self::Skin2d),
            _ => None,
        }
    }
}

/// `skin-3d` or `skin-2d` (also `3d` and `2d`), in any case; a legacy one-item JSON array is
/// read as its item.
// TODO(1.0): the one-item-array branch is a legacy stored-value shape, parsed inside
// aster_forge_config::parse_single_string_enum_selection; remove when a Forge release drops
// that branch (the parser lives there, so the removal happens with its version bump).
impl FromStr for TexturePreviewEngine {
    type Err = ConfigValueProblem;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_single_string_enum_selection(value, "skin-3d or skin-2d", Self::from_name)
    }
}

impl fmt::Display for TexturePreviewEngine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl SettingValue for TexturePreviewEngine {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringEnum;
}

/// Quality/latency tradeoff for the 3D preview renderer; maps onto the render
/// crate's [`SkinPreviewProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TexturePreviewQualityProfile {
    /// Lowest latency, minimal anti-aliasing.
    Fast,
    /// Balanced latency and smoothing (the default).
    Default,
    /// Highest smoothing, slowest render.
    Quality,
}

impl TexturePreviewQualityProfile {
    /// Every profile in canonical order, used for validation and schema docs.
    pub const ALL: [Self; 3] = [Self::Fast, Self::Default, Self::Quality];

    /// Lowercase name as stored in the runtime config value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Default => "default",
            Self::Quality => "quality",
        }
    }

    fn from_name(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|profile| profile.as_str() == value)
    }

    /// The supersampling factor the profile stands for.
    const fn supersampling(self) -> u8 {
        match self {
            Self::Fast => 1,
            Self::Default => DEFAULT_TEXTURE_PREVIEW_3D_SUPERSAMPLING,
            Self::Quality => 3,
        }
    }
}

/// `fast`, `default` or `quality`, in any case; a legacy one-item JSON array is read as its
/// item.
// TODO(1.0): the one-item-array branch is a legacy stored-value shape, parsed inside
// aster_forge_config::parse_single_string_enum_selection; remove when a Forge release drops
// that branch (the parser lives there, so the removal happens with its version bump).
impl FromStr for TexturePreviewQualityProfile {
    type Err = ConfigValueProblem;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_single_string_enum_selection(value, "fast, default, or quality", Self::from_name)
    }
}

impl fmt::Display for TexturePreviewQualityProfile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl SettingValue for TexturePreviewQualityProfile {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::StringEnum;
}

/// Runtime view of the texture preview settings, holding the canonical
/// [`TexturePreviewSpec`] resolved from the stored settings.
#[derive(Debug, Clone)]
pub struct RuntimeTexturePreviewPolicy {
    /// Fully resolved preview parameters.
    pub spec: TexturePreviewSpec,
}

impl RuntimeTexturePreviewPolicy {
    /// The policy the stored settings give. The supersampling factor follows the quality
    /// profile until a factor other than the default one is stored.
    ///
    /// # Errors
    /// Returns the [`ConfigReadError`] of a stored value that does not parse.
    pub fn build(values: &SyncConfigSnapshot<Product>) -> Result<Self, ConfigReadError> {
        let profile = TEXTURE_PREVIEW_PROFILE.read(values)?;
        let supersampling = match TEXTURE_PREVIEW_3D_SUPERSAMPLING.read(values)?.get::<u8>() {
            DEFAULT_TEXTURE_PREVIEW_3D_SUPERSAMPLING => profile.supersampling(),
            configured => configured,
        };
        Ok(Self {
            spec: TexturePreviewSpec {
                engine: TEXTURE_PREVIEW_ENGINE.read(values)?,
                profile,
                width: TEXTURE_PREVIEW_WIDTH.read(values)?.get(),
                height: TEXTURE_PREVIEW_HEIGHT.read(values)?.get(),
                background: TEXTURE_PREVIEW_BACKGROUND.read(values)?,
                show_outer_layer: TEXTURE_PREVIEW_SHOW_OUTER_LAYER.read(values)?.get(),
                scale: TEXTURE_PREVIEW_3D_SCALE.read(values)?.get(),
                pitch: TEXTURE_PREVIEW_3D_PITCH.read(values)?.get(),
                front_yaw: TEXTURE_PREVIEW_3D_FRONT_YAW.read(values)?.get(),
                back_yaw: TEXTURE_PREVIEW_3D_BACK_YAW.read(values)?.get(),
                spacing_3d: TEXTURE_PREVIEW_3D_SPACING.read(values)?.get(),
                x_offset: TEXTURE_PREVIEW_3D_X_OFFSET.read(values)?.get(),
                y_offset: TEXTURE_PREVIEW_3D_Y_OFFSET.read(values)?.get(),
                center_y: TEXTURE_PREVIEW_3D_CENTER_Y.read(values)?.get(),
                supersampling,
                padding_2d: TEXTURE_PREVIEW_2D_PADDING.read(values)?.get(),
                spacing_2d: TEXTURE_PREVIEW_2D_SPACING.read(values)?.get(),
            },
        })
    }
}

/// Canonical preview parameters used for URL fingerprints and renderer options.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TexturePreviewSpec {
    /// Renderer selection (3D or 2D).
    pub engine: TexturePreviewEngine,
    /// 3D quality profile.
    pub profile: TexturePreviewQualityProfile,
    /// Output image width in pixels.
    pub width: u32,
    /// Output image height in pixels.
    pub height: u32,
    /// Background fill behind the rendered model.
    pub background: TexturePreviewBackground,
    /// Whether the outer (hat) skin layer is drawn.
    pub show_outer_layer: bool,
    /// 3D model scale.
    pub scale: f32,
    /// 3D camera pitch, in degrees.
    pub pitch: f32,
    /// 3D front-face yaw, in degrees.
    pub front_yaw: f32,
    /// 3D back-face yaw, in degrees.
    pub back_yaw: f32,
    /// 3D front/back view spacing.
    pub spacing_3d: f32,
    /// 3D horizontal offset of the rendered group.
    pub x_offset: f32,
    /// 3D vertical offset of the rendered group.
    pub y_offset: f32,
    /// 3D vertical center ratio (0 top, 1 bottom).
    pub center_y: f32,
    /// 3D supersampling factor (1 = off).
    pub supersampling: u8,
    /// 2D layout padding, in pixels.
    pub padding_2d: u32,
    /// 2D face spacing, in pixels.
    pub spacing_2d: u32,
}

impl TexturePreviewSpec {
    /// Converts the resolved parameters into the render crate's options
    /// struct for the selected engine.
    pub fn renderer_options(&self) -> TexturePreviewOptions {
        match self.engine {
            TexturePreviewEngine::Skin3d => {
                let mut options = SkinPreviewOptions::from_profile(match self.profile {
                    TexturePreviewQualityProfile::Fast => SkinPreviewProfile::Fast,
                    TexturePreviewQualityProfile::Default => SkinPreviewProfile::Default,
                    TexturePreviewQualityProfile::Quality => SkinPreviewProfile::Quality,
                });
                options.output_width = self.width;
                options.output_height = self.height;
                options.scale = self.scale;
                options.pitch_degrees = self.pitch;
                options.front_yaw_degrees = self.front_yaw;
                options.back_yaw_degrees = self.back_yaw;
                options.view_spacing = self.spacing_3d;
                options.horizontal_offset = self.x_offset;
                options.vertical_offset = self.y_offset;
                options.center_y_ratio = self.center_y;
                options.background = self.background.rgba();
                options.show_outer_layer = self.show_outer_layer;
                options.supersampling = self.supersampling;
                TexturePreviewOptions::Skin3d(options)
            }
            TexturePreviewEngine::Skin2d => TexturePreviewOptions::Skin2d(Skin2dPreviewOptions {
                output_width: self.width,
                output_height: self.height,
                padding: self.padding_2d,
                view_spacing: self.spacing_2d,
                background: self.background.rgba(),
                show_outer_layer: self.show_outer_layer,
            }),
        }
    }
}

/// Background fill for rendered previews: transparent or a solid RGBA color.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "rgba", rename_all = "snake_case")]
pub enum TexturePreviewBackground {
    /// No background; the PNG keeps an alpha channel.
    #[default]
    Transparent,
    /// Solid RGBA fill color.
    Solid([u8; 4]),
}

impl TexturePreviewBackground {
    /// Returns the color for the renderer; `None` when transparent.
    pub fn rgba(self) -> Option<Rgba<u8>> {
        match self {
            Self::Transparent => None,
            Self::Solid(rgba) => Some(Rgba(rgba)),
        }
    }

    /// Canonical string form stored in the runtime config value
    /// ("transparent" or `#rrggbbaa`).
    pub fn wire_value(self) -> String {
        match self {
            Self::Transparent => "transparent".to_string(),
            Self::Solid([red, green, blue, alpha]) => {
                format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
            }
        }
    }
}

/// `transparent` or `none`, `white`, `black`, `#RRGGBB` or `#RRGGBBAA`, in any case.
impl FromStr for TexturePreviewBackground {
    type Err = SettingValueError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim().to_ascii_lowercase();
        match value.as_str() {
            "transparent" | "none" => Ok(Self::Transparent),
            "white" => Ok(Self::Solid([255, 255, 255, 255])),
            "black" => Ok(Self::Solid([0, 0, 0, 255])),
            _ => parse_hex_background(&value)
                .map(Self::Solid)
                .ok_or_else(|| {
                    SettingValueError::new(
                        "texture_preview_background",
                        SettingValueProblem::NotABackground,
                    )
                }),
        }
    }
}

impl fmt::Display for TexturePreviewBackground {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.wire_value())
    }
}

impl SettingValue for TexturePreviewBackground {
    const VALUE_TYPE: ConfigValueType = ConfigValueType::String;
}

fn parse_hex_background(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.is_ascii() {
        return None;
    }
    let byte = |start: usize| {
        hex.get(start..start + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some([byte(0)?, byte(2)?, byte(4)?, alpha])
}

#[cfg(test)]
mod tests;
