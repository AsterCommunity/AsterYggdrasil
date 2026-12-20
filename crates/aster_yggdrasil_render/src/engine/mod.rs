//! Preview engine implementations.
//!
//! Engines are split by rendering strategy instead of by output format. The 3D
//! engine projects Minecraft player cuboids, while the 2D engine draws the raw
//! texture layout. Both engines share input validation and image encoding from
//! `render.rs`.

pub(crate) mod skin2d;
pub(crate) mod skin3d;

use image::RgbaImage;

use crate::error::RenderError;

pub(crate) fn validate_skin_dimensions(texture: &RgbaImage) -> Result<(), RenderError> {
    let (width, height) = texture.dimensions();
    let ratio_valid = width % 64 == 0
        && (height == width || height.checked_mul(2).is_some_and(|double| double == width));
    if width == 0 || height == 0 || !ratio_valid {
        return Err(RenderError::InvalidDimensions { width, height });
    }
    Ok(())
}

/// Upper bound for one render's pixel allocations: the final canvas and the
/// supersampled internal canvas each stay at or under this pixel count, so a
/// single render allocates at most about 16 MB of RGBA buffers. This crate is
/// a public API over caller-shaped numbers; the budget lives here, not at the
/// callers (review 2026-12-20 m9).
pub(crate) const MAX_RENDER_PIXELS: u64 = 4_194_304;

/// Rejects an empty canvas and any (width, height, supersampling) whose final
/// or supersampled pixel count would exceed [`MAX_RENDER_PIXELS`].
pub(crate) fn validate_output_budget(
    width: u32,
    height: u32,
    supersampling: u32,
) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Err(RenderError::InvalidOutputSize { width, height });
    }
    let width_64 = u64::from(width);
    let height_64 = u64::from(height);
    let scale = u64::from(supersampling);
    let over_budget = |pixels: Option<u64>| pixels.is_none_or(|value| value > MAX_RENDER_PIXELS);
    let final_pixels = width_64.checked_mul(height_64);
    let supersampled_pixels = width_64
        .checked_mul(scale)
        .and_then(|scaled_width| scaled_width.checked_mul(height_64))
        .and_then(|pixels| pixels.checked_mul(scale));
    if over_budget(final_pixels) || over_budget(supersampled_pixels) {
        return Err(RenderError::OutputBudgetExceeded {
            width,
            height,
            max_pixels: MAX_RENDER_PIXELS,
        });
    }
    Ok(())
}
