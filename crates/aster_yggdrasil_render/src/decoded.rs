//! Decoded Minecraft skin texture type.

use image::{GenericImageView, ImageFormat, RgbaImage};

use crate::{engine::validate_skin_dimensions, error::RenderError};

/// Decoded and validated Minecraft skin texture.
///
/// Byte-oriented APIs are convenient, but they decode PNG data on every render.
/// Batch renderers can decode once into `DecodedSkin`, then reuse it with
/// workspace rendering APIs to avoid repeated decoder and source-image
/// allocations.
#[derive(Debug, Clone)]
pub struct DecodedSkin {
    image: RgbaImage,
}

impl DecodedSkin {
    /// Decode PNG bytes and validate that the dimensions match a Minecraft skin
    /// layout: 64x64, 64x32 legacy, or an HD multiple of those layouts.
    pub fn from_png_bytes(bytes: &[u8]) -> Result<Self, RenderError> {
        let image = decode_skin_png(bytes)?;
        validate_skin_dimensions(&image)?;
        Ok(Self { image })
    }

    /// Borrow the decoded RGBA texture.
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// Return decoded texture dimensions.
    pub fn dimensions(&self) -> (u32, u32) {
        self.image.dimensions()
    }

    /// Whether the skin uses the legacy 64x32 layout.
    pub fn is_legacy_layout(&self) -> bool {
        self.image
            .height()
            .checked_mul(2)
            .is_some_and(|double_height| double_height == self.image.width())
    }
}

pub(crate) fn decode_skin_png(bytes: &[u8]) -> Result<RgbaImage, RenderError> {
    // Hard decode ceilings enforced while the decoder allocates: nothing
    // legitimate approaches them (HD skins are multiples of the 64-wide
    // layouts), and a hostile PNG must not allocate an unbounded buffer
    // before `validate_skin_dimensions` gets to run (review 2026-12-20 m9).
    const MAX_SKIN_DIMENSION: u32 = 16_384;
    /// 64 MiB of decoded RGBA: 16 MiB pixels, 4096 vanilla 64x64 skins.
    const MAX_SKIN_ALLOC_BYTES: u64 = 67_108_864;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SKIN_DIMENSION);
    limits.max_image_height = Some(MAX_SKIN_DIMENSION);
    limits.max_alloc = Some(MAX_SKIN_ALLOC_BYTES);
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), ImageFormat::Png);
    reader.limits(limits);
    let image = reader.decode().map_err(RenderError::InvalidPng)?;
    // `max_alloc` bounds the decoder's own buffer, which holds the PNG's raw
    // color type — a grayscale or RGB source decodes into a smaller buffer
    // than RGBA. The RGBA conversion allocates after the decoder, so its size
    // is checked here against the same ceiling (local CodeRabbit round,
    // 2026-12-21).
    let (width, height) = image.dimensions();
    let rgba_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4));
    if rgba_bytes.is_none_or(|bytes| bytes > MAX_SKIN_ALLOC_BYTES) {
        return Err(RenderError::InvalidPng(image::ImageError::Limits(
            image::error::LimitError::from_kind(image::error::LimitErrorKind::InsufficientMemory),
        )));
    }
    Ok(image.to_rgba8())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

    use super::*;

    fn png_bytes(image: RgbaImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    /// A PNG wider than the decode ceiling is refused by the decoder's own
    /// limits, before any layout validation runs (review 2026-12-20 m9).
    #[test]
    fn a_skin_over_the_decode_limit_is_rejected() {
        let bytes = png_bytes(RgbaImage::from_pixel(20_000, 8, Rgba([255, 0, 0, 255])));
        let error = DecodedSkin::from_png_bytes(&bytes).unwrap_err();
        assert!(
            matches!(error, RenderError::InvalidPng(_)),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn a_vanilla_skin_decodes_within_the_limits() {
        let bytes = png_bytes(RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 255])));
        assert_eq!(
            DecodedSkin::from_png_bytes(&bytes).unwrap().dimensions(),
            (64, 64)
        );
    }

    /// A grayscale PNG whose raw buffer passes the decoder budget but whose
    /// RGBA conversion would exceed it is refused: the budget bounds the RGBA
    /// output, not the raw buffer (local CodeRabbit round, 2026-12-21).
    /// 6144x6144 grayscale decodes to ~37.7 MiB raw (under the 64 MiB
    /// budget) and ~151 MiB RGBA (over it); its dimensions stay under the
    /// 16384 ceiling and 6144 is a valid HD multiple (64 x 96), so only the
    /// RGBA check can refuse it.
    #[test]
    fn a_skin_over_the_rgba_budget_is_rejected() {
        let gray = image::GrayImage::from_pixel(6144, 6144, image::Luma([128]));
        let mut bytes = Vec::new();
        DynamicImage::ImageLuma8(gray)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        let error = DecodedSkin::from_png_bytes(&bytes).unwrap_err();
        assert!(
            matches!(error, RenderError::InvalidPng(_)),
            "unexpected error: {error}"
        );
    }
}
